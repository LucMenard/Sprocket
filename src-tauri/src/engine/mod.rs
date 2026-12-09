//! The workflow engine. It walks a run through its workflow's steps (see steps.rs for how):
//! - an agent or action step starts a job on the agent host and moves on when the job succeeds;
//! - an approval step opens a gate that waits, for hours if need be, for someone to decide;
//! - a condition takes one branch, a loop takes its items through its steps, a few at a time;
//! - a tool ask (an agent asking before a tool call) waits for an answer that goes back to the host.
//!
//! All state is in SQLite and every change also writes an activity row, so the app can restart
//! (or the host crash) without losing track: gates survive, running jobs come back Interrupted.

mod approvals;
mod board;
mod colleagues;
mod findings;
mod pull_request;
mod review;
mod script;
mod questions;
mod team;
mod signals;
mod steps;
mod talk;
mod transcript;
pub mod triggers;
mod views;
pub use views::RUNS_SHOWN;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;

use crate::db::{Db, NOW};
use crate::error::{AppError, Result};
use crate::host::protocol::{Behavior, CoreMessage, HostMessage};
use crate::workflow::{self, Workflow};
use steps::{load_run, Ended, Out};
pub use approvals::{PendingApproval, RuleView};
pub use views::Held;
pub use board::NoteView;
pub use findings::{FindingView, NewFinding};
pub use pull_request::PullRequestRef;
pub use review::{AppliedChange, Edited, ProposalView};
pub use signals::Signal;
pub use questions::{NewQuestion, QuestionView};
pub use views::{ActivityView, McpServers, RunView, TicketRef};

/// The longest request a webhook may send: it becomes part of agents' prompts.
const MAX_HOOK_REQUEST: usize = 20_000;

/// Where the engine's effects go: the agent host, and the UI that shows runs.
pub trait Sink: Send + Sync {
    fn send(&self, message: CoreMessage) -> bool;
    fn host_ready(&self) -> bool;
    /// Runs changed: the UI reloads them
    fn changed(&self);
    /// An agent said something: only the event stream hears of it (the UI polls a running transcript)
    fn said(&self) {}
}

/// What the agent host tells the engine.
pub enum HostEvent {
    Message(HostMessage),
    /// The host process ended: whatever it was running is gone
    Exited,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartRun {
    pub workflow: String,
    /// None: a run on the folder, with no Jira ticket
    #[serde(default)]
    pub ticket: Option<TicketRef>,
    /// A GitHub pull request instead of a ticket (LeafDiff); never both
    #[serde(default)]
    pub pull_request: Option<PullRequestRef>,
    /// The ticket's worktree, made by Tracket; the pull request's checkout, made by LeafDiff; the repository, for
    /// a run with neither
    pub folder: String,
    pub started_by: String,
    /// What someone asked for in words (Tracket's "Ask an agent"); its steps read it as `{{ request }}`
    #[serde(default)]
    pub request: Option<String>,
}

pub struct Engine {
    db: Db,
    sink: Box<dyn Sink>,
    workflows_dir: PathBuf,
    /// The most one run may spend (Settings › Agents)
    run_budget: std::sync::Mutex<Option<f64>>,
    /// Script steps' processes
    scripts: script::Runner,
    /// Itself, for the threads that run scripts; unset (as in tests) holds them in `held_scripts` instead
    me: std::sync::OnceLock<std::sync::Weak<Engine>>,
    held_scripts: std::sync::Mutex<Vec<script::ScriptStart>>,
}

/// `ABC-123`, the same rule as Tracket's.
/// What a run started from outside works on: a ticket, a pull request, or neither (the folder alone).
#[derive(Clone, Copy)]
struct Subject<'a> {
    ticket: Option<&'a TicketRef>,
    pull_request: Option<&'a PullRequestRef>,
}

impl Subject<'_> {
    const NONE: Subject<'static> = Subject { ticket: None, pull_request: None };
}

fn valid_issue_key(key: &str) -> bool {
    let Some((project, number)) = key.split_once('-') else { return false };
    project.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && project.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit())
}

impl Engine {
    pub fn new(db: Db, sink: Box<dyn Sink>, workflows_dir: PathBuf) -> Self {
        Self {
            db,
            sink,
            workflows_dir,
            run_budget: std::sync::Mutex::new(None),
            scripts: script::Runner::default(),
            me: std::sync::OnceLock::new(),
            held_scripts: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// Lets the engine run script steps, each on a thread of its own. Called once, at start.
    pub fn run_scripts(self: &std::sync::Arc<Self>) {
        let _ = self.me.set(std::sync::Arc::downgrade(self));
    }

    /// Runs script steps after the change that started them is saved; their end is another change.
    fn start_scripts(&self, scripts: Vec<script::ScriptStart>) {
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            self.held_scripts.lock().unwrap_or_else(|e| e.into_inner()).extend(scripts);
            return;
        };
        for s in scripts {
            let me = me.clone();
            std::thread::spawn(move || {
                let end = me.scripts.run(&s);
                me.script_ended(&s.job_id, end);
            });
        }
    }

    /// A script step's process ended (or couldn't start).
    fn script_ended(&self, job_id: &str, end: script::ScriptEnd) {
        if let Err(e) = self.change(|conn, out| steps::script_ended(conn, job_id, end, out)) {
            log::warn!("engine: a script ended: {}", e.message);
        }
    }

    /// The most one run may spend from now on; none: no such limit. Jobs already working keep theirs.
    pub fn set_run_budget(&self, budget: Option<f64>) {
        *self.run_budget.lock().unwrap_or_else(|e| e.into_inner()) = budget;
    }

    /// Every recent run's state, newest first, with its workflow's name and its number: what notifications watch.
    pub fn run_states(&self) -> Result<Vec<(String, String, String, i64)>> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut statement = conn.prepare("SELECT id, state, workflow_name, number FROM runs ORDER BY started_at DESC LIMIT 200")?;
        let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Runs one change in a transaction, then sends what it queued for the host and tells the UI.
    fn change<T>(&self, f: impl FnOnce(&Connection, &mut Out) -> Result<T>) -> Result<T> {
        self.change_and(true, f)
    }

    fn change_and<T>(&self, notify: bool, f: impl FnOnce(&Connection, &mut Out) -> Result<T>) -> Result<T> {
        let (value, prepare) = self.apply(notify, f)?;
        self.prepare_worktrees(prepare);
        Ok(value)
    }

    /// The change itself: the transaction, then the host's messages and the UI.
    fn apply<T>(&self, notify: bool, f: impl FnOnce(&Connection, &mut Out) -> Result<T>) -> Result<(T, Vec<steps::Prepare>)> {
        let mut out =
            Out {
                ready: self.sink.host_ready(),
                messages: Vec::new(),
                workflows_dir: self.workflows_dir.clone(),
                prepare: Vec::new(),
                scripts: Vec::new(),
                kill_scripts: Vec::new(),
                run_budget: *self.run_budget.lock().unwrap_or_else(|e| e.into_inner()),
            };
        let value = {
            let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
            let tx = conn.unchecked_transaction()?;
            let value = f(&tx, &mut out)?;
            tx.commit()?;
            value
        };
        for message in out.messages {
            self.sink.send(message);
        }
        for job_id in &out.kill_scripts {
            self.scripts.kill(job_id);
        }
        self.start_scripts(out.scripts);
        if notify {
            self.sink.changed();
        }
        Ok((value, out.prepare))
    }

    /// Worktrees for launch steps on another ticket: git runs here, outside the transaction, then each step goes on
    /// (which may ask for more).
    fn prepare_worktrees(&self, mut queue: Vec<steps::Prepare>) {
        while !queue.is_empty() {
            let p = queue.remove(0);
            let folder = crate::worktree::ticket_worktree(std::path::Path::new(&p.from), &p.key);
            match self.apply(true, |conn, out| steps::prepared(conn, &p.job_id, folder, out)) {
                Ok(((), more)) => queue.extend(more),
                Err(e) => log::warn!("engine: launching on {}: {}", p.key, e.message),
            }
        }
    }

    /// Starts a workflow on a ticket. `req.folder` comes from the local API and becomes the agents' working
    /// directory: only a git working tree on this computer is accepted, as resolved by `worktree_folder`.
    pub fn start_run(&self, req: StartRun) -> Result<RunView> {
        let wf = self.workflow(&req.workflow)?;
        let subject = Subject { ticket: req.ticket.as_ref(), pull_request: req.pull_request.as_ref() };
        self.start_workflow(&wf, subject, &req.folder, &req.started_by, req.request.as_deref())
    }

    fn workflow(&self, id: &str) -> Result<Workflow> {
        workflow::load_all(&self.workflows_dir)?
            .workflows
            .into_iter()
            .find(|w| w.id == id)
            .ok_or_else(|| AppError::new("notFound", format!("No workflow `{id}`")))
    }

    /// Run now, from Sprocket: on a repository, with no ticket.
    pub fn run_now(&self, workflow: &str, folder: &str, request: Option<&str>) -> Result<RunView> {
        let wf = self.workflow(workflow)?;
        self.start_workflow(&wf, Subject::NONE, folder, "You, in Sprocket", request)
    }

    /// A webhook call: only a workflow with a webhook trigger, in that trigger's folder (never one the caller names).
    pub fn start_from_webhook(&self, workflow: &str, request: Option<&str>, ticket: Option<&TicketRef>) -> Result<RunView> {
        let wf = self.workflow(workflow)?;
        let trigger = wf
            .triggers
            .iter()
            .find(|t| t.webhook)
            .ok_or_else(|| AppError::new("notFound", format!("{} has no webhook trigger", wf.name)))?;
        if trigger.off {
            return Err(AppError::new("conflict", format!("The webhook of {} is turned off", wf.name)));
        }
        if request.is_some_and(|r| r.chars().count() > MAX_HOOK_REQUEST) {
            return Err(AppError::new("invalid", format!("The request is longer than {MAX_HOOK_REQUEST} characters")));
        }
        let folder = trigger.folder.clone().unwrap_or_default();
        let request = request.map(str::to_string).or_else(|| trigger.request.clone());
        self.start_workflow(&wf, Subject { ticket, pull_request: None }, &folder, "Webhook", request.as_deref())
    }

    /// Starts each schedule whose time has come: called every few seconds, with the time now.
    pub fn tick_schedules(&self, now: chrono::DateTime<chrono::Local>) -> Result<()> {
        for wf in workflow::load_all(&self.workflows_dir)?.workflows {
            // A schedule turned off isn't looked at: turned on again, a time that went by long ago is skipped
            for t in wf.triggers.iter().filter(|t| t.schedule.is_some() && !t.off) {
                let Ok(cron) = workflow::cron(t.schedule.as_deref().unwrap_or_default()) else { continue };
                let key = triggers::mark_key(t);
                let last = {
                    let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
                    triggers::last_looked(&conn, &wf.id, &key)?
                };
                let due = triggers::due(&cron, last, now);
                let started = (due == triggers::Due::Start).then(|| {
                    self.start_workflow(&wf, Subject::NONE, t.folder.as_deref().unwrap_or_default(), "Schedule", t.request.as_deref())
                });
                if due == triggers::Due::No && last.is_some() {
                    continue;
                }
                let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
                let result = started.as_ref().map(|r| r.as_ref().map(|run| run.id.as_str()).map_err(|e| e.message.as_str()));
                triggers::mark(&conn, &wf.id, &key, now, result)?;
                drop(conn);
                if let Some(Err(e)) = &started {
                    log::warn!("The schedule of {} started nothing: {}", wf.name, e.message);
                    self.sink.changed();
                }
            }
        }
        Ok(())
    }

    /// The workflow's triggers: when schedules run next, and what each last started.
    pub fn trigger_statuses(&self, workflow: &str) -> Result<Vec<triggers::TriggerStatus>> {
        let wf = self.workflow(workflow)?;
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        triggers::statuses(&conn, &wf, chrono::Local::now())
    }

    /// Starts `wf` on its subject (a ticket, a pull request, or the folder alone), in `folder`, which must be a git
    /// working tree on this computer (`worktree_folder`): it becomes the agents' working directory.
    fn start_workflow(&self, wf: &Workflow, subject: Subject, folder: &str, started_by: &str, request: Option<&str>) -> Result<RunView> {
        let Subject { ticket, pull_request } = subject;
        if ticket.is_some() && pull_request.is_some() {
            return Err(AppError::new("invalid", "A run works on a ticket or on a pull request, not both"));
        }
        if let Some(t) = ticket {
            if !valid_issue_key(&t.key) {
                return Err(AppError::new("invalid", "The ticket key must look like ABC-123"));
            }
        }
        if let Some(pr) = pull_request {
            pr.check().map_err(|e| AppError::new("invalid", e))?;
            if !wf.offer_for_pull_requests {
                return Err(AppError::new("invalid", format!("{} isn't offered for pull requests", wf.name)));
            }
        }
        let folder = worktree_folder(folder)?;
        let request = request.map(str::trim).filter(|r| !r.is_empty()).map(str::to_string);
        if wf.for_requests && request.is_none() {
            return Err(AppError::new("invalid", format!("{} runs what you ask: say what you want done", wf.name)));
        }
        let none = TicketRef { key: String::new(), title: String::new(), url: String::new() };
        let ticket = ticket.unwrap_or(&none);
        let run_id = self.change(|conn, out| {
            let id = steps::create_run(
                conn,
                steps::NewRun {
                    wf,
                    ticket_key: &ticket.key,
                    ticket_title: &ticket.title,
                    ticket_url: &ticket.url,
                    pull_request,
                    folder: &folder,
                    started_by,
                    request: request.as_deref(),
                    parent_job: None,
                    root_run: None,
                    after_run: None,
                },
            )?;
            steps::drive(conn, &id, out)?;
            Ok(id)
        })?;
        self.run(&run_id)
    }

    /// Approve or reject a pending gate or tool ask.
    pub fn decide(&self, approval_id: &str, approve: bool, reason: Option<String>, by: &str) -> Result<()> {
        self.decide_with(approval_id, approve, reason, by, false).map(|_| ())
    }

    /// Like `decide`; `always` also remembers an approved tool ask as a rule, so the same ask is answered by itself
    /// next time. Returns the rule, or None when nothing was remembered (a gate, a rejection, or an ask too open
    /// to remember).
    pub fn decide_with(&self, approval_id: &str, approve: bool, reason: Option<String>, by: &str, always: bool) -> Result<Option<RuleView>> {
        self.decide_core(approval_id, approve, reason, by, always, false)
    }

    /// Decides now. A held approval can only be decided by its own timer (`release`), so a direct decision can't
    /// slip past an undo.
    fn decide_core(&self, approval_id: &str, approve: bool, reason: Option<String>, by: &str, always: bool, release: bool) -> Result<Option<RuleView>> {
        if always && !approve {
            return Err(AppError::new("invalid", "Only an approval can be remembered as always"));
        }
        self.change(|conn, out| {
            let rule = if always { approvals::remember(conn, approval_id, by)? } else { None };
            // kind, run, job, the agent's ask, and whether a decision is held
            type Pending = (String, String, Option<String>, Option<String>, bool);
            let row: Option<Pending> = conn
                .query_row(
                    "SELECT kind, run_id, job_id, ask_id, hold_until IS NOT NULL FROM approvals WHERE id = ?1 AND state = 'pending'",
                    [approval_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .optional()?;
            let Some((kind, run_id, job_id, ask_id, held)) = row else {
                return Err(AppError::new("conflict", "That approval was already decided, or has expired"));
            };
            if held && !release {
                return Err(AppError::new("conflict", "That approval is already decided and about to apply: undo it first to decide again"));
            }
            let state = if approve { "approved" } else { "rejected" };
            conn.execute(
                &format!("UPDATE approvals SET state = ?2, reason = ?3, decided_by = ?4, decided_at = {NOW},
                    hold_decision = NULL, hold_reason = NULL, hold_by = NULL, hold_always = 0, hold_until = NULL WHERE id = ?1"),
                params![approval_id, state, reason, by],
            )?;
            steps::activity(conn, &run_id, job_id.as_deref(), &format!("{kind}.{state}"), &match &reason { Some(r) => format!("{by}: {r}"), None => by.to_string() })?;
            let job_id = job_id.unwrap_or_default();

            if kind == "tool" {
                out.messages.push(CoreMessage::ToolAnswer {
                    ask_id: ask_id.unwrap_or_default(),
                    behavior: if approve { Behavior::Allow } else { Behavior::Deny },
                    message: reason,
                });
                conn.execute("UPDATE jobs SET state = 'running' WHERE id = ?1 AND state = 'waiting'", [&job_id])?;
                steps::refresh_waiting(conn, &run_id)?;
                return Ok(rule);
            }

            // A run stopped elsewhere (an interrupted loop item) can't go on from here: resume it first.
            // Returning the error rolls the whole decision back.
            let run = load_run(conn, &run_id)?;
            if !steps::is_active(&run.state) {
                return Err(AppError::new("conflict", format!("The run is {}: resume it before deciding", run.state)));
            }
            let gate = steps::job(conn, &job_id)?.ok_or_else(|| AppError::new("notFound", "No such job"))?;
            if gate.kind == "team" {
                // A team stopped at a limit: go on, or fail the step
                team::decide_limit(conn, &run, &gate, approve, out)?;
                steps::drive(conn, &run_id, out)?;
                return Ok(rule);
            }
            if approve {
                steps::end_job(conn, &job_id, Ended { output: reason.as_deref(), ..Ended::new("done") })?;
            } else {
                steps::end_job(conn, &job_id, Ended { error: reason.as_deref(), ..Ended::new("rejected") })?;
                board::note_rejection(conn, &run, &gate, by, reason.as_deref(), out)?;
                let feedback = reason.unwrap_or_else(|| "Rejected without a reason".into());
                steps::send_back(conn, &run, &gate, feedback, out)?;
            }
            steps::drive(conn, &run_id, out)?;
            Ok(rule)
        })
    }

    /// Decides in `seconds` unless undone first (see `approvals::hold`). The run goes on only when the time is up.
    pub fn hold_decision(&self, approval_id: &str, approve: bool, reason: Option<String>, by: &str, always: bool, seconds: u32) -> Result<Held> {
        self.change(|conn, _| approvals::hold(conn, approval_id, approve, reason.as_deref(), by, always, seconds))
    }

    /// Takes a held decision back, while its time has not passed.
    pub fn undo_decision(&self, approval_id: &str, by: &str) -> Result<()> {
        self.change(|conn, _| {
            let (run_id, job_id) = approvals::undo(conn, approval_id)?;
            steps::activity(conn, &run_id, job_id.as_deref(), "approval.undone", by)
        })
    }

    /// Applies the held decisions whose time has passed. Returns how many.
    pub fn apply_due_decisions(&self) -> usize {
        let due = {
            let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
            approvals::due(&conn).unwrap_or_default()
        };
        let mut applied = 0;
        for d in due {
            match self.decide_core(&d.id, d.approve, d.reason, &d.by, d.always, true) {
                Ok(_) => applied += 1,
                // Its run was cancelled meanwhile: the approval expired, nothing to apply
                Err(e) => log::warn!("engine: applying a held decision: {}", e.message),
            }
        }
        applied
    }

    /// Every pending approval of every run, oldest first.
    pub fn pending_approvals(&self) -> Result<Vec<PendingApproval>> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        approvals::pending(&conn)
    }

    /// The picture the event stream compares: the pending approvals and every run's state, read together.
    pub fn picture(&self) -> Result<crate::events::Picture> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        Ok(crate::events::Picture::new(approvals::pending(&conn)?, approvals::run_states(&conn)?).with_said(transcript::active_counts(&conn)?))
    }

    /// How an approval ended, for the event stream.
    pub fn approval_state(&self, id: &str) -> Option<String> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        approvals::state_of(&conn, id).ok().flatten()
    }

    /// What "always allow" remembered.
    pub fn approval_rules(&self) -> Result<Vec<RuleView>> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        approvals::rules(&conn)
    }

    pub fn remove_approval_rule(&self, id: i64) -> Result<()> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        approvals::remove(&conn, id)
    }

    /// A person's note on a run's board, for everyone or for someone (`to`: a step or an agent type).
    pub fn post_note(&self, run_id: &str, by: &str, body: &str, to: Option<&str>) -> Result<NoteView> {
        self.change(|conn, out| {
            board::person_may_post(conn, run_id)?;
            let id = board::post(conn, run_id, board::NewNote { job_id: None, author: by, agent: None, to, body }, out)?;
            Ok(board::notes(conn, run_id, Some(id - 1))?.remove(0))
        })
    }

    pub fn cancel_run(&self, run_id: &str, by: &str) -> Result<()> {
        self.change(|conn, out| {
            let run = load_run(conn, run_id)?;
            // A failed run can be closed too, so it no longer shows as failed in Tracket
            if !steps::is_active(&run.state) && !matches!(run.state.as_str(), "interrupted" | "failed") {
                return Err(AppError::new("conflict", format!("The run is already {}", run.state)));
            }
            // The runs its launch steps started stop with it
            steps::cancel(conn, run_id, by, out)?;
            // Their workflows have room again
            steps::wake_queued(conn, out)
        })
    }

    /// Stops one agent while it works (see `steps::stop_job`): an agent or action step, or a talk after one. A team
    /// member is stopped with its team's step, by cancelling the run.
    pub fn stop_job(&self, job_id: &str, by: &str) -> Result<()> {
        self.change(|conn, out| {
            let job = steps::job(conn, job_id)?.ok_or_else(|| AppError::new("notFound", "No such job"))?;
            if !matches!(job.kind.as_str(), "agent" | "action" | "chat" | "script") {
                return Err(AppError::new("conflict", "Only an agent's own session or a script can be stopped; cancel the run to stop the rest"));
            }
            if !matches!(job.state.as_str(), "running" | "waiting") {
                return Err(AppError::new("conflict", format!("The agent is not working: it is {}", job.state)));
            }
            steps::stop_job(conn, &job, by, out)
        })
    }

    /// Runs a failed or interrupted step again. An agent resumes its session when it has one.
    pub fn retry_job(&self, job_id: &str) -> Result<()> {
        self.change(|conn, out| {
            let job = steps::job(conn, job_id)?.ok_or_else(|| AppError::new("notFound", "No such job"))?;
            let run = load_run(conn, &job.run_id)?;
            let retryable = matches!(job.state.as_str(), "failed" | "interrupted" | "rejected") && !job.superseded;
            if !retryable || !matches!(run.state.as_str(), "failed" | "interrupted") {
                return Err(AppError::new("conflict", "Only a failed or interrupted step of a stopped run can be retried"));
            }
            steps::retry(conn, &run, &job, out)
        })
    }

    /// A message from you to the agent of a step: read at its next turn while it works, or a chat on its session
    /// once it has ended. The run never waits for it.
    pub fn say_to_job(&self, job_id: &str, text: &str) -> Result<()> {
        self.change(|conn, out| talk::say(conn, job_id, text, None, out))
    }

    /// A message from an app (over the local API). Never on a pull request's run: those agents read someone else's
    /// code and nothing but reading runs there without asking, so an app asks questions instead.
    pub fn say_from_app(&self, job_id: &str, text: &str, by: &str) -> Result<()> {
        self.change(|conn, out| {
            let j = steps::job(conn, job_id)?.ok_or_else(|| AppError::new("notFound", "No such job"))?;
            if load_run(conn, &j.run_id)?.pr_key.is_some() {
                return Err(AppError::new("invalid", "An agent reviewing a pull request can't be talked to from here: ask a question instead"));
            }
            talk::say(conn, job_id, text, Some(by), out)
        })
    }

    /// The conversation with a step's agent, from line `after` on.
    pub fn transcript(&self, job_id: &str, after: i64) -> Result<transcript::Transcript> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        transcript::project(&conn, job_id, after)
    }

    pub fn on_host(&self, event: HostEvent) {
        // An agent's messages come by the dozen: the transcript polls for them instead of every run reloading
        let notify = !matches!(event, HostEvent::Message(HostMessage::JobMessage { .. }));
        let result = self.change_and(notify, |conn, out| match event {
            HostEvent::Message(message) => {
                if questions::on_host(conn, &message, out)? {
                    return Ok(());
                }
                steps::on_host_message(conn, message, out)
            }
            HostEvent::Exited => {
                review::interrupt_all(conn, "The agent host stopped")?;
                questions::interrupt_all(conn, "The agent host stopped")?;
                steps::interrupt_all(conn, "The agent host stopped")
            }
        });
        if let Err(e) = result {
            log::warn!("engine: {}", e.message);
        }
        if !notify {
            self.sink.said();
        }
    }

    /// At start: nothing is running yet, so whatever was running before is Interrupted.
    pub fn recover(&self) -> Result<()> {
        self.change(|conn, _| {
            review::interrupt_all(conn, "Sprocket was closed while it ran")?;
            questions::interrupt_all(conn, "Sprocket was closed while it was answered")?;
            approvals::clear_holds(conn)?;
            steps::interrupt_scripts(conn, "Sprocket was closed while it ran")?;
            steps::interrupt_all(conn, "Sprocket was closed while it ran")
        })
    }

    fn agent_types(&self) -> Result<crate::agent::AgentList> {
        Ok(crate::agent::load_all(&crate::agent::dir_next_to(&self.workflows_dir))?)
    }

    /// A quick read-only question to an agent, outside any run (see `questions`).
    pub fn ask(&self, q: NewQuestion) -> Result<QuestionView> {
        let agents = self.agent_types()?;
        let id = self.change(|conn, out| questions::ask(conn, &agents, q, out))?;
        self.question(&id)
    }

    pub fn question(&self, id: &str) -> Result<QuestionView> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        questions::view(&conn, id)
    }

    /// Another question in the same session.
    pub fn follow_up(&self, id: &str, question: &str) -> Result<QuestionView> {
        let agents = self.agent_types()?;
        self.change(|conn, out| questions::follow_up(conn, &agents, id, question, out))?;
        self.question(id)
    }

    pub fn cancel_question(&self, id: &str) -> Result<QuestionView> {
        self.change(|conn, out| questions::cancel(conn, id, out))?;
        self.question(id)
    }

    pub fn runs(&self, ticket: Option<&str>) -> Result<Vec<RunView>> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        views::runs(&conn, views::RunsOf::from(ticket))
    }

    /// The latest `limit` runs (older ones on request), and every run still going.
    pub fn runs_up_to(&self, ticket: Option<&str>, limit: u32) -> Result<Vec<RunView>> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        views::runs_up_to(&conn, views::RunsOf::from(ticket), limit)
    }

    /// A run's findings, the same reports merged (see `findings::list`).
    pub fn findings(&self, run_id: &str) -> Result<Vec<FindingView>> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        steps::load_run(&conn, run_id)?;
        findings::list(&conn, run_id)
    }

    /// A pull request's runs (`owner/name#412`), newest first.
    pub fn pull_request_runs(&self, key: &str) -> Result<Vec<RunView>> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        views::runs(&conn, views::RunsOf::PullRequest(&key.to_ascii_lowercase()))
    }

    /// The latest run of each ticket, in a few words.
    pub fn tickets(&self) -> Result<Vec<views::TicketSummary>> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        views::tickets(&conn)
    }

    pub fn run(&self, run_id: &str) -> Result<RunView> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        views::run(&conn, run_id)
    }

    pub fn activity(&self, limit: u32) -> Result<Vec<ActivityView>> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        views::activity(&conn, limit)
    }

    pub fn mcp_servers(&self) -> Result<McpServers> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        views::mcp_servers(&conn)
    }

    /// What went wrong for each shared agent type in its latest runs, newest first: the signals no applied or
    /// dismissed proposal has used up.
    pub fn signals(&self) -> Result<std::collections::BTreeMap<String, Vec<Signal>>> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        review::open_signals(&conn)
    }

    /// Starts a review of a shared agent type: one model call that reads its file and its signals. Its answer
    /// comes later, as a proposal.
    pub fn start_review(&self, agent: &str) -> Result<ProposalView> {
        self.start_review_with(agent, &review::model())
    }

    fn start_review_with(&self, agent: &str, model: &str) -> Result<ProposalView> {
        let agents_dir = crate::agent::dir_next_to(&self.workflows_dir);
        self.change(|conn, out| review::start(conn, out, &agents_dir, agent, model))
    }

    /// The latest reviews and what came of them, of one agent type or of all, newest first.
    pub fn proposals(&self, agent: Option<&str>) -> Result<Vec<ProposalView>> {
        let agents_dir = crate::agent::dir_next_to(&self.workflows_dir);
        // Reading them is also when a review that never answered is given up. The UI isn't told: it is the one asking
        self.change_and(false, |conn, out| {
            review::expire(conn, out)?;
            review::list(conn, &agents_dir, agent)
        })
    }

    /// A shared agent type was deleted: its review or proposal still waiting ends there.
    pub fn agent_deleted(&self, agent: &str) -> Result<()> {
        self.change(|conn, _| review::agent_deleted(conn, agent))
    }

    /// Applies a pending proposal to its agent type, as it is or as the person changed it first.
    pub fn apply_proposal(&self, id: &str, by: &str, edited: Option<Edited>) -> Result<ProposalView> {
        let dirs = crate::catalog::Dirs::new(&self.workflows_dir);
        self.change(|conn, _| review::apply(conn, &dirs, id, by, edited))
    }

    /// Rejects a pending proposal with a note, which the next review of the agent type reads.
    pub fn reject_proposal(&self, id: &str, by: &str, note: &str) -> Result<ProposalView> {
        let agents_dir = crate::agent::dir_next_to(&self.workflows_dir);
        self.change(|conn, _| review::reject(conn, &agents_dir, id, by, note))
    }

    /// Closes a proposal with no note; the signals it read don't come back.
    pub fn dismiss_proposal(&self, id: &str, by: &str) -> Result<ProposalView> {
        let agents_dir = crate::agent::dir_next_to(&self.workflows_dir);
        self.change(|conn, _| review::dismiss(conn, &agents_dir, id, by))
    }

    /// Puts back the instructions and description an agent type had before its latest applied proposal. Asks
    /// first (`changed`) when the file was edited since, unless `force`.
    pub fn restore_proposal(&self, id: &str, by: &str, force: bool) -> Result<()> {
        let dirs = crate::catalog::Dirs::new(&self.workflows_dir);
        self.change(|conn, _| review::restore(conn, &dirs, id, by, force))
    }

    /// The proposals applied to an agent type, newest first, with the counts of its runs before and after each.
    pub fn agent_changes(&self, agent: &str) -> Result<Vec<AppliedChange>> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        review::changes(&conn, agent)
    }

    /// The agent session's messages, as the SDK sent them.
    pub fn job_messages(&self, job_id: &str) -> Result<Vec<serde_json::Value>> {
        let conn = self.db.0.lock().unwrap_or_else(|e| e.into_inner());
        views::job_messages(&conn, job_id)
    }
}

/// The folder agents may work in, as `start_run` gets it from the local API: an absolute path on this computer
/// to the top of a git working tree (Tracket's ticket worktrees are). It is resolved first, so `..` and links
/// can't lead out of it, and the resolved path is what is kept. A relative path, a network share, or any other
/// folder (the home folder, `C:\Windows`…) is refused.
pub fn worktree_folder(input: &str) -> Result<String> {
    let invalid = |why: &str| AppError::new("invalid", format!("The worktree folder {why}"));
    let given = std::path::Path::new(input.trim());
    if !given.is_absolute() {
        return Err(invalid("must be a full path"));
    }
    let resolved = std::fs::canonicalize(given).map_err(|_| invalid("doesn't exist"))?;
    if !resolved.is_dir() {
        return Err(invalid("isn't a folder"));
    }
    // Windows resolves a local drive to `\\?\C:\…` and a share to `\\?\UNC\…`
    let text = resolved.to_string_lossy().to_string();
    let local = match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.to_string(),
        Some(_) => return Err(invalid("must be on this computer")),
        None if text.starts_with(r"\\") => return Err(invalid("must be on this computer")),
        None => text,
    };
    // A repository has a `.git` folder, a linked worktree a `.git` file
    if !resolved.join(".git").exists() {
        return Err(invalid("must be the top of a git working tree"));
    }
    Ok(local)
}
