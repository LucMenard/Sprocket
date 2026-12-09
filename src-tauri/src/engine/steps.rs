//! How a run moves on. `drive` walks the workflow's steps and, from the jobs written so far, works out
//! what is done, what is still going, and what starts now: the next agent or approval, a condition's
//! branch, a loop's next items. It runs after every change, so nothing else has to know what comes next.
//!
//! A job is a step done once in one place: the workflow itself (scope `""`), or an item of a loop
//! (`each[2]/`, nested `each[2]/files[0]/`). Jobs redone after a rejection or a retry stay in the history,
//! superseded. Every function works inside the caller's transaction and queues host messages in `Out`,
//! which are sent only once the transaction has committed.

use std::path::PathBuf;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use crate::db::NOW;
use crate::error::{AppError, Result};
use crate::expr;
use crate::host::protocol::{AgentSpec, BoardAccess, CoreMessage, HostMessage, Limits};
use crate::workflow::{as_template, ActionKind, ItemFailure, Step, StepKind, Workflow, MAX_ITEMS, SCRIPT_MINUTES};

use super::script::{ScriptEnd, ScriptStart};

pub struct Out {
    pub ready: bool,
    pub messages: Vec<CoreMessage>,
    /// Where a launch step finds the workflow it starts
    pub workflows_dir: PathBuf,
    /// Worktrees to make once the change is saved, for launch steps on another ticket
    pub prepare: Vec<Prepare>,
    /// Script steps to run once the change is saved
    pub scripts: Vec<ScriptStart>,
    /// Script steps to stop once the change is saved, by job
    pub kill_scripts: Vec<String>,
    /// The most one run may spend (Settings › Agents); none: no such limit
    pub run_budget: Option<f64>,
}

/// What the run has left to spend, when runs have a budget: what its jobs cost so far, taken off it. A job still
/// working counts once it ends, so jobs side by side may go past it.
pub fn budget_left(conn: &Connection, run_id: &str, out: &Out) -> Result<Option<f64>> {
    let Some(budget) = out.run_budget else { return Ok(None) };
    let spent: f64 = conn.query_row("SELECT coalesce(sum(cost_usd), 0) FROM jobs WHERE run_id = ?1", [run_id], |r| r.get(0))?;
    Ok(Some(budget - spent))
}

/// The agent's budget: its own, or what the run has left where that is less.
pub fn within_budget(spec: &mut AgentSpec, left: f64) {
    let left = left.max(0.01);
    let mut limits = spec.limits.unwrap_or(Limits { max_turns: None, budget_usd: None, minutes: None });
    limits.budget_usd = Some(limits.budget_usd.map_or(left, |b| b.min(left)));
    spec.limits = Some(limits);
}

pub struct RunRow {
    pub id: String,
    pub number: i64,
    /// What someone asked for, on a run started from a request
    pub request: Option<String>,
    pub wf: Workflow,
    pub ticket_key: String,
    pub ticket_title: String,
    pub ticket_url: String,
    /// What a run started by LeafDiff works on, instead of a ticket
    pub pull_request: Option<super::PullRequestRef>,
    /// Set on a run on a pull request, even when its stored JSON can't be read any more: agents then still work as
    /// on someone else's code
    pub pr_key: Option<String>,
    pub folder: String,
    pub state: String,
}

impl RunRow {
    /// A run started on a schedule, a webhook or by hand in Sprocket may have no Jira ticket: its key is empty
    pub fn has_ticket(&self) -> bool {
        !self.ticket_key.is_empty()
    }

    /// What the run works on, as the first lines of an agent's prompt.
    pub fn heading(&self) -> String {
        if let Some(pr) = &self.pull_request {
            pr.heading()
        } else if self.has_ticket() {
            format!("Jira ticket {}: {}\n{}", self.ticket_key, self.ticket_title, self.ticket_url)
        } else {
            format!("The repository at {}. This run has no Jira ticket.", self.folder)
        }
    }
}

pub fn new_id() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("OS random source");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn is_active(state: &str) -> bool {
    matches!(state, "running" | "waiting")
}

/// One row of the activity log; `job_id` puts it in that job's log too.
pub fn activity(conn: &Connection, run_id: &str, job_id: Option<&str>, what: &str, detail: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO activity (run_id, job_id, what, detail) VALUES (?1, ?2, ?3, ?4)",
        params![run_id, job_id, what, detail],
    )?;
    Ok(())
}

pub fn load_run(conn: &Connection, run_id: &str) -> Result<RunRow> {
    let row = conn
        .query_row(
            "SELECT workflow_json, ticket_key, ticket_title, ticket_url, folder, state, number, request, pull_request, pr_key
             FROM runs WHERE id = ?1",
            [run_id],
            |r| {
                let pr: (Option<String>, Option<String>) = (r.get(8)?, r.get(9)?);
                Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, pr))
            },
        )
        .optional()?
        .ok_or_else(|| AppError::new("notFound", "No such run"))?;
    let wf = serde_json::from_str(&row.0).map_err(|e| AppError::new("database", format!("Run {run_id}: {e}")))?;
    Ok(RunRow {
        id: run_id.into(),
        number: row.6,
        request: row.7,
        wf,
        ticket_key: row.1,
        ticket_title: row.2,
        ticket_url: row.3,
        pull_request: row.8 .0.and_then(|j| serde_json::from_str(&j).ok()),
        pr_key: row.8 .1,
        folder: row.4,
        state: row.5,
    })
}

pub fn set_run_state(conn: &Connection, run_id: &str, state: &str) -> Result<()> {
    let ended = if is_active(state) { "NULL".to_string() } else { NOW.to_string() };
    conn.execute(&format!("UPDATE runs SET state = ?2, ended_at = {ended} WHERE id = ?1"), params![run_id, state])?;
    Ok(())
}

/// Waiting while anything is pending, running otherwise; a finished run stays as it is.
pub fn refresh_waiting(conn: &Connection, run_id: &str) -> Result<()> {
    let state: String = conn.query_row("SELECT state FROM runs WHERE id = ?1", [run_id], |r| r.get(0))?;
    if !is_active(&state) {
        return Ok(());
    }
    let pending: i64 =
        conn.query_row("SELECT count(*) FROM approvals WHERE run_id = ?1 AND state = 'pending'", [run_id], |r| r.get(0))?;
    set_run_state(conn, run_id, if pending > 0 { "waiting" } else { "running" })
}

pub struct Ended<'a> {
    pub state: &'a str,
    pub output: Option<&'a str>,
    pub error: Option<&'a str>,
    pub cost: Option<f64>,
    pub data: Option<&'a Value>,
}

impl<'a> Ended<'a> {
    pub fn new(state: &'a str) -> Self {
        Self { state, output: None, error: None, cost: None, data: None }
    }
}

pub fn end_job(conn: &Connection, job_id: &str, e: Ended) -> Result<()> {
    conn.execute(
        &format!(
            "UPDATE jobs SET state = ?2, output = coalesce(?3, output), error = ?4, cost_usd = coalesce(?5, cost_usd),
             data = coalesce(?6, data), ended_at = {NOW} WHERE id = ?1"
        ),
        params![job_id, e.state, e.output, e.error, e.cost, e.data.map(Value::to_string)],
    )?;
    Ok(())
}

/// Pending approvals of a run (or of one job) can no longer be answered. Gates too when `gates`.
pub fn expire_approvals(conn: &Connection, run_id: &str, job_id: Option<&str>, gates: bool) -> Result<()> {
    conn.execute(
        &format!(
            "UPDATE approvals SET state = 'expired', decided_at = {NOW}
             WHERE run_id = ?1 AND state = 'pending' AND (?2 IS NULL OR job_id = ?2) AND (kind = 'tool' OR ?3)"
        ),
        params![run_id, job_id, gates],
    )?;
    Ok(())
}

// ---- Jobs and scopes ----

pub struct Job {
    pub id: String,
    pub run_id: String,
    pub step_id: String,
    pub scope: String,
    pub kind: String,
    pub state: String,
    pub output: Option<String>,
    pub data: Option<String>,
    pub session: Option<String>,
    pub superseded: bool,
}

const JOB_COLUMNS: &str = "id, run_id, step_id, scope, kind, state, output, data, sdk_session_id, superseded";

fn job_from_row(r: &rusqlite::Row) -> rusqlite::Result<Job> {
    Ok(Job {
        id: r.get(0)?,
        run_id: r.get(1)?,
        step_id: r.get(2)?,
        scope: r.get(3)?,
        kind: r.get(4)?,
        state: r.get(5)?,
        output: r.get(6)?,
        data: r.get(7)?,
        session: r.get(8)?,
        superseded: r.get(9)?,
    })
}

/// The run a job belongs to (empty when there is no such job).
fn steps_run_of(conn: &Connection, job_id: &str) -> Result<String> {
    Ok(conn.query_row("SELECT run_id FROM jobs WHERE id = ?1", [job_id], |r| r.get(0)).optional()?.unwrap_or_default())
}

pub fn job(conn: &Connection, job_id: &str) -> Result<Option<Job>> {
    Ok(conn.query_row(&format!("SELECT {JOB_COLUMNS} FROM jobs WHERE id = ?1"), [job_id], job_from_row).optional()?)
}

/// The step's job in that scope that counts: the latest one not superseded.
fn current(conn: &Connection, run_id: &str, scope: &str, step_id: &str) -> Result<Option<Job>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {JOB_COLUMNS} FROM jobs WHERE run_id = ?1 AND scope = ?2 AND step_id = ?3 AND superseded = 0
                 ORDER BY rowid DESC LIMIT 1"
            ),
            params![run_id, scope, step_id],
            job_from_row,
        )
        .optional()?)
}

fn item_scope(scope: &str, loop_id: &str, index: usize) -> String {
    format!("{scope}{loop_id}[{index}]/")
}

/// `each[2]/files[0]/` → `[("each", 2), ("files", 0)]`
fn scope_parts(scope: &str) -> Vec<(&str, usize)> {
    scope
        .split('/')
        .filter(|p| !p.is_empty())
        .filter_map(|p| {
            let (id, rest) = p.split_once('[')?;
            Some((id, rest.strip_suffix(']')?.parse().ok()?))
        })
        .collect()
}

/// The first `n` levels of a scope.
fn scope_prefix(scope: &str, n: usize) -> String {
    scope.split_inclusive('/').take(n).collect()
}

/// Whether anything has happened in a loop item yet.
fn started(conn: &Connection, run_id: &str, scope: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM jobs WHERE run_id = ?1 AND superseded = 0 AND substr(scope, 1, length(?2)) = ?2)",
        params![run_id, scope],
        |r| r.get(0),
    )?)
}

/// What a finished job gives to the steps after it: its JSON output, its text, a loop's results.
fn value_of(job: &Job) -> Value {
    if job.state != "done" {
        return Value::Null;
    }
    if job.kind == "loop" {
        return job.output.as_deref().and_then(|o| serde_json::from_str(o).ok()).unwrap_or(Value::Null);
    }
    if let Some(data) = job.data.as_deref().and_then(|d| serde_json::from_str(d).ok()) {
        return data;
    }
    job.output.clone().map(Value::String).unwrap_or(Value::Null)
}

/// The value of a path (`steps.triage.output.files`, `file`) for a step running in `scope`.
fn lookup(conn: &Connection, run: &RunRow, scope: &str, path: &[String]) -> Result<Value> {
    let parts = scope_parts(scope);
    if path[0] == "request" {
        return Ok(run.request.clone().map(Value::String).unwrap_or(Value::Null));
    }
    if path[0] == "pr" {
        // `{{ pr.number }}`, `{{ pr.baseRef }}`: null on a run with no pull request
        let pr = run.pull_request.as_ref().map(|p| serde_json::to_value(p).expect("serializable")).unwrap_or(Value::Null);
        return Ok(expr::dig(pr, &path[1..]));
    }
    if path[0] == "steps" {
        let (Some(id), Some(place)) = (path.get(1), path.get(1).and_then(|id| run.wf.find(id))) else {
            return Ok(Value::Null);
        };
        // The step is in the loops around this one (checked when the workflow was loaded): same items
        let levels = place.loops.len();
        if levels > parts.len() {
            return Ok(Value::Null);
        }
        let job = current(conn, &run.id, &scope_prefix(scope, levels), id)?;
        return Ok(expr::dig(job.as_ref().map(value_of).unwrap_or(Value::Null), path.get(3..).unwrap_or_default()));
    }
    // A loop's item: the innermost loop with that name
    for level in (0..parts.len()).rev() {
        let (loop_id, index) = parts[level];
        let Some(place) = run.wf.find(loop_id) else { continue };
        if place.step.item.as_deref() != Some(path[0].as_str()) {
            continue;
        }
        let items: Value = current(conn, &run.id, &scope_prefix(scope, level), loop_id)?
            .and_then(|j| j.data)
            .and_then(|d| serde_json::from_str(&d).ok())
            .unwrap_or(Value::Null);
        let item = items.get(index).cloned().unwrap_or(Value::Null);
        return Ok(expr::dig(item, &path[1..]));
    }
    Ok(Value::Null)
}

fn evaluate(conn: &Connection, run: &RunRow, scope: &str, e: &expr::Expr) -> Value {
    e.eval(&|path| {
        lookup(conn, run, scope, path).unwrap_or_else(|err| {
            log::warn!("engine: reading {}: {}", path.join("."), err.message);
            Value::Null
        })
    })
}

/// A text with its `{{ … }}` filled in.
pub fn render(conn: &Connection, run: &RunRow, scope: &str, text: &str) -> String {
    let template = as_template(text);
    let lookup = |path: &[String]| lookup(conn, run, scope, path).unwrap_or(Value::Null);
    expr::render(&template, &lookup).unwrap_or_else(|_| text.to_string())
}

fn insert_job(conn: &Connection, run_id: &str, scope: &str, step_id: &str, kind: &str, state: &str) -> Result<String> {
    let attempt: i64 = conn.query_row(
        "SELECT count(*) + 1 FROM jobs WHERE run_id = ?1 AND step_id = ?2 AND scope = ?3",
        [run_id, step_id, scope],
        |r| r.get(0),
    )?;
    let id = new_id();
    conn.execute(
        &format!(
            "INSERT INTO jobs (id, run_id, step_id, scope, kind, state, attempt, started_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, {NOW})"
        ),
        params![id, run_id, step_id, scope, kind, state, attempt],
    )?;
    Ok(id)
}

/// `fix` in a loop item reads `fix (each 3)` in the logs.
pub fn label(step: &str, scope: &str) -> String {
    match scope_parts(scope).last() {
        Some((loop_id, index)) => format!("{step} ({loop_id} {})", index + 1),
        None => step.to_string(),
    }
}

// ---- Starting a step ----

pub fn agent_spec(run: &RunRow, agent_id: &str) -> Result<AgentSpec> {
    let wf = &run.wf;
    let a = wf
        .agents
        .iter()
        .find(|a| a.id == agent_id)
        .ok_or_else(|| AppError::new("database", format!("The workflow has no agent `{agent_id}`")))?;
    let board = match (wf.board, a.board) {
        (false, _) => BoardAccess::Off,
        (true, false) => BoardAccess::Read,
        (true, true) => BoardAccess::Post,
    };
    // Who it may ask: the workflow's colleagues, when its agent type may ask (an ask's own job clears it)
    let colleagues = if a.colleagues {
        wf.colleagues
            .can_ask
            .iter()
            .map(|id| crate::host::protocol::Colleague { id: id.clone(), description: wf.agents.iter().find(|x| &x.id == id).and_then(|x| x.description.clone()) })
            .collect()
    } else {
        Vec::new()
    };
    // A pull request's checkout is someone else's code: nothing there runs unasked, whatever the agent type says
    let on_pr = run.pr_key.is_some();
    let ask = if on_pr && a.ask == crate::agent::AskPolicy::Never { crate::agent::AskPolicy::BeforeWrites } else { a.ask };
    Ok(AgentSpec {
        model: a.model.clone(),
        ask,
        tools: a.tools.clone(),
        mcp: a.mcp.clone(),
        instructions: a.instructions.clone(),
        board,
        colleagues,
        // Its agent type's own stop rules; none set: Claude Code's
        limits: (!a.limits.is_none()).then_some(Limits { max_turns: a.limits.max_turns, budget_usd: a.limits.budget_usd, minutes: a.limits.minutes }),
        read_only: false,
        team: None,
        allow_bash: a.allow_bash.clone(),
        // Set by the step that starts it (`findings: true`)
        findings: false,
        folder_only: false,
        // Nor do its `.claude/` settings, hooks and CLAUDE.md load
        user_settings_only: on_pr,
    })
}

/// The last line of a comment an action posts: Tracket finds it to show the comment came from Sprocket.
pub fn comment_signature(run: &RunRow) -> String {
    format!("— Posted by Sprocket · {} #{}", run.wf.name, run.number)
}

fn compose_prompt(conn: &Connection, run: &RunRow, step: &Step, scope: &str, feedback: Option<&str>) -> String {
    let mut prompt = format!(
        "{}\n\nYou are the {} agent of the workflow \"{}\", run by Sprocket. Your step: {}.\n",
        run.heading(),
        step.agent.as_deref().unwrap_or("assigned"),
        run.wf.name,
        label(&step.id, scope),
    );
    // Only an agent given MCP servers can reach Jira
    let has_mcp = run.wf.agents.iter().any(|a| Some(a.id.as_str()) == step.agent.as_deref() && !a.mcp.is_empty());
    if let Some(action) = &step.action {
        let text = render(conn, run, scope, &action.text);
        let to = action.to.as_deref().map(|t| render(conn, run, scope, t)).unwrap_or_default();
        prompt.push_str(&match action.kind {
            // Signed, so Tracket can show it came from Sprocket
            ActionKind::Comment => format!(
                "\nAdd this comment to the Jira ticket {}, exactly as written, with its last line:\n\n{text}\n\n{}\n",
                run.ticket_key,
                comment_signature(run)
            ),
            ActionKind::Status => {
                let note = if text.trim().is_empty() { String::new() } else { format!("\n{text}\n") };
                format!("\nMove the Jira ticket {} to the status \"{to}\".\n{note}", run.ticket_key)
            }
            ActionKind::Slack => format!("\nPost this message to the Slack channel {to}, exactly as written:\n\n{text}\n"),
            ActionKind::Other => format!("\n{text}\n"),
        });
        prompt.push_str("\nDo only this, nothing else, then answer with one line saying what you did.\n");
        return prompt;
    }
    if let Some(request) = &run.request {
        prompt.push_str(&format!("\n## What was asked\n\n{request}\n"));
    }
    if has_mcp && run.has_ticket() {
        prompt.push_str("Read the ticket (description, comments, linked issues) with your Jira tools when you need its details.\n");
    }
    let asker = run.wf.agents.iter().find(|a| Some(a.id.as_str()) == step.agent.as_deref());
    if asker.is_some_and(|a| a.colleagues) && !run.wf.colleagues.can_ask.is_empty() {
        let who: Vec<String> = run
            .wf
            .colleagues
            .can_ask
            .iter()
            .map(|id| match run.wf.agents.iter().find(|a| &a.id == id).and_then(|a| a.description.as_deref()) {
                Some(d) => format!("{id} ({d})"),
                None => id.clone(),
            })
            .collect();
        prompt.push_str(&format!(
            "You can ask another agent type a question with ask_agent, up to {} times in this step: {}.\n",
            run.wf.colleagues.max_asks,
            who.join(", ")
        ));
    }
    if run.wf.board {
        let posts = run.wf.agents.iter().find(|a| Some(a.id.as_str()) == step.agent.as_deref()).is_none_or(|a| a.board);
        prompt.push_str(if posts {
            "This run has a board shared by its agents and the people following it. Start by reading it with read_notes: \
             earlier steps and people leave remarks there, and why a result was rejected. Post with post_note what a later \
             step or a person should know that your result doesn't say.\n"
        } else {
            "This run has a board shared by its agents and the people following it. Start by reading it with read_notes: \
             earlier steps and people leave remarks there, and why a result was rejected.\n"
        });
    }
    if step.findings {
        prompt.push_str(
            "Report each problem you find with report_finding, as you find it: its severity (high: it breaks something or \
             is a security hole; medium: it should be fixed before merging; low: worth a look), a short title, the file and \
             line it is about (leave them out for the change as a whole), what goes wrong and in which situation, and the \
             code that should replace those lines when you have it. Report each problem once, and only what you can tie \
             to a concrete failure. Your final message is a short summary of the review: name the high and medium \
             findings by their titles, and don't repeat their details.\n",
        );
    }
    if let Some(instructions) = &step.instructions {
        prompt.push_str(&format!("\n{}\n", render(conn, run, scope, instructions)));
    }
    if let Some(input) = &step.input {
        prompt.push_str(&format!("\n## Input from earlier steps\n\n{}\n", render(conn, run, scope, input)));
    }
    if let Some(feedback) = feedback {
        prompt.push_str(&format!("\n## Your previous result was rejected\n\n{feedback}\n\nTake this into account.\n"));
    }
    if !step.output.is_empty() {
        let fields: Vec<String> = step.output.iter().map(|f| f.name.clone()).collect();
        prompt.push_str(&format!("\nEnd with your result as the structured output ({}).\n", fields.join(", ")));
    }
    prompt
}

/// Starts an agent, action or approval step in `scope`.
fn start_step(conn: &Connection, run: &RunRow, step: &Step, scope: &str, feedback: Option<String>, session: Option<String>, out: &mut Out) -> Result<Status> {
    let name = label(&step.id, scope);
    if step.kind == StepKind::Script {
        return start_script(conn, run, step, scope, out);
    }
    if step.kind == StepKind::Team {
        return super::team::start(conn, run, step, scope, feedback, out);
    }
    if step.kind == StepKind::Launch {
        return launch(conn, run, step, scope, None, out);
    }
    if step.kind == StepKind::Approval {
        let job_id = insert_job(conn, &run.id, scope, &step.id, "approval", "waiting")?;
        let summary = step
            .input
            .as_deref()
            .map(|t| render(conn, run, scope, t))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("Approve the step `{name}`"));
        conn.execute(
            &format!("INSERT INTO approvals (id, kind, run_id, job_id, summary, state, created_at) VALUES (?1, 'gate', ?2, ?3, ?4, 'pending', {NOW})"),
            params![new_id(), run.id, job_id, summary],
        )?;
        activity(conn, &run.id, Some(&job_id), "gate.opened", &name)?;
        return Ok(Status::Busy);
    }

    let kind = if step.kind == StepKind::Action { "action" } else { "agent" };
    if !out.ready {
        let job_id = insert_job(conn, &run.id, scope, &step.id, kind, "interrupted")?;
        end_job(conn, &job_id, Ended { error: Some("The agent host isn't running"), ..Ended::new("interrupted") })?;
        activity(conn, &run.id, Some(&job_id), "job.interrupted", "The agent host isn't running")?;
        return Ok(Status::Interrupted);
    }
    let job_id = insert_job(conn, &run.id, scope, &step.id, kind, "running")?;
    let on_ticket = step.action.as_ref().is_some_and(|a| matches!(a.kind, ActionKind::Comment | ActionKind::Status));
    if on_ticket && !run.has_ticket() {
        return fail_job(conn, &run.id, &job_id, "This run has no Jira ticket to comment on or move");
    }
    let mut agent = agent_spec(run, step.agent.as_deref().unwrap_or_default())?;
    agent.findings = step.findings;
    if let Some(left) = budget_left(conn, &run.id, out)? {
        if left <= 0.0 {
            let budget = out.run_budget.unwrap_or_default();
            return fail_job(conn, &run.id, &job_id, &format!("The run used its budget of ${budget:.2} (Settings › Agents)"));
        }
        within_budget(&mut agent, left);
    }
    let cwd = run.folder.clone();
    let output_schema = step.output_schema();
    activity(conn, &run.id, Some(&job_id), if session.is_some() { "job.resumed" } else { "job.started" }, &name)?;
    out.messages.push(match session {
        Some(sdk_session_id) => CoreMessage::JobResume {
            job_id,
            cwd,
            sdk_session_id,
            prompt: "You were interrupted. Continue your step where you left off.".into(),
            agent,
            output_schema,
        },
        None => CoreMessage::JobStart { job_id, cwd, prompt: compose_prompt(conn, run, step, scope, feedback.as_deref()), agent, output_schema },
    });
    Ok(Status::Busy)
}

// ---- Driving a run ----

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Status {
    Done,
    /// Something runs, or waits for someone
    Busy,
    Failed,
    Interrupted,
}

fn status_of(state: &str) -> Status {
    match state {
        "done" => Status::Done,
        // A launch step waits for its ticket's worktree, or for its workflow to have room
        "running" | "waiting" | "preparing" | "queued" => Status::Busy,
        "interrupted" => Status::Interrupted,
        _ => Status::Failed,
    }
}

fn block(conn: &Connection, run: &RunRow, steps: &[Step], scope: &str, out: &mut Out) -> Result<Status> {
    for step in steps {
        match node(conn, run, step, scope, out)? {
            Status::Done => continue,
            other => return Ok(other),
        }
    }
    Ok(Status::Done)
}

fn node(conn: &Connection, run: &RunRow, step: &Step, scope: &str, out: &mut Out) -> Result<Status> {
    let job = current(conn, &run.id, scope, &step.id)?;
    match step.kind {
        StepKind::Launch => match job {
            None => launch(conn, run, step, scope, None, out),
            Some(j) if j.state == "queued" => launch(conn, run, step, scope, Some(&j), out),
            Some(j) => Ok(status_of(&j.state)),
        },
        StepKind::Agent | StepKind::Action | StepKind::Approval | StepKind::Team | StepKind::Script => match job {
            None => start_step(conn, run, step, scope, None, None, out),
            Some(j) => Ok(status_of(&j.state)),
        },
        StepKind::Condition => {
            let branch = match job {
                Some(j) if j.state == "done" => j.output.unwrap_or_default(),
                Some(j) => return Ok(status_of(&j.state)),
                None => {
                    let text = step.condition.as_deref().unwrap_or_default();
                    let job_id = insert_job(conn, &run.id, scope, &step.id, "condition", "running")?;
                    match expr::parse(text) {
                        Ok(e) => {
                            let branch = if expr::truthy(&evaluate(conn, run, scope, &e)) { "then" } else { "else" };
                            end_job(conn, &job_id, Ended { output: Some(branch), ..Ended::new("done") })?;
                            activity(conn, &run.id, Some(&job_id), "condition.decided", &format!("{}: {branch}", label(&step.id, scope)))?;
                            branch.to_string()
                        }
                        Err(why) => {
                            end_job(conn, &job_id, Ended { error: Some(&why), ..Ended::new("failed") })?;
                            activity(conn, &run.id, Some(&job_id), "job.failed", &why)?;
                            return Ok(Status::Failed);
                        }
                    }
                }
            };
            block(conn, run, if branch == "then" { &step.then } else { &step.otherwise }, scope, out)
        }
        StepKind::Switch => {
            // The case taken: its name, or `default`
            let taken = match job {
                Some(j) if j.state == "done" => j.output.unwrap_or_default(),
                Some(j) => return Ok(status_of(&j.state)),
                None => {
                    let job_id = insert_job(conn, &run.id, scope, &step.id, "switch", "running")?;
                    match expr::parse(step.switch.as_deref().unwrap_or_default()).and_then(|e| pick_case(step, &evaluate(conn, run, scope, &e))) {
                        Ok(taken) => {
                            end_job(conn, &job_id, Ended { output: Some(&taken), ..Ended::new("done") })?;
                            activity(conn, &run.id, Some(&job_id), "switch.decided", &format!("{}: {taken}", label(&step.id, scope)))?;
                            taken
                        }
                        Err(why) => return fail_job(conn, &run.id, &job_id, &why),
                    }
                }
            };
            match step.cases.iter().position(|c| *c == taken) {
                Some(i) => block(conn, run, &step.branches[i], scope, out),
                None => block(conn, run, &step.otherwise, scope, out),
            }
        }
        StepKind::ForEach => for_each(conn, run, step, scope, job, out),
        // No job of its own: its state is its branches'. Every branch is driven, so all of them start
        StepKind::Parallel => {
            let mut statuses = Vec::with_capacity(step.branches.len());
            for lane in &step.branches {
                statuses.push(block(conn, run, lane, scope, out)?);
            }
            Ok([Status::Busy, Status::Interrupted, Status::Failed].into_iter().find(|s| statuses.contains(s)).unwrap_or(Status::Done))
        }
    }
}

/// The switch's case for this value, compared as text, ignoring case and spaces around: `bug` matches "Bug " and
/// `2` the number 2. No case: `default` when the switch has steps there, else the step fails.
fn pick_case(step: &Step, value: &Value) -> std::result::Result<String, String> {
    let text = expr::to_text(value);
    let text = text.trim();
    if let Some(case) = step.cases.iter().find(|c| c.trim().eq_ignore_ascii_case(text)) {
        return Ok(case.clone());
    }
    if !step.otherwise.is_empty() {
        return Ok("default".into());
    }
    let cases = step.cases.join(", ");
    Err(if text.is_empty() { format!("The switch got no value, and has no default (cases: {cases})") } else { format!("No case for \"{text}\", and no default (cases: {cases})") })
}

/// A loop: its items go through its steps, `parallel` at a time; it ends when they all have.
fn for_each(conn: &Connection, run: &RunRow, step: &Step, scope: &str, job: Option<Job>, out: &mut Out) -> Result<Status> {
    let job = match job {
        Some(j) => j,
        None => {
            let job_id = insert_job(conn, &run.id, scope, &step.id, "loop", "running")?;
            let items = match expr::parse(step.for_each.as_deref().unwrap_or_default()).map(|e| evaluate(conn, run, scope, &e)) {
                Ok(Value::Array(items)) if items.len() <= MAX_ITEMS => Ok(items),
                Ok(Value::Array(items)) => Err(format!("{} items, more than the {MAX_ITEMS} a loop takes", items.len())),
                Ok(Value::Null) => Ok(Vec::new()),
                // One value (text, a number…) is a list of one
                Ok(one) => Ok(vec![one]),
                Err(why) => Err(why),
            };
            match items {
                Ok(items) => {
                    conn.execute("UPDATE jobs SET data = ?2 WHERE id = ?1", params![job_id, Value::Array(items.clone()).to_string()])?;
                    activity(conn, &run.id, Some(&job_id), "loop.started", &format!("{}: {} items", label(&step.id, scope), items.len()))?;
                }
                Err(why) => {
                    end_job(conn, &job_id, Ended { error: Some(&why), ..Ended::new("failed") })?;
                    activity(conn, &run.id, Some(&job_id), "job.failed", &why)?;
                    return Ok(Status::Failed);
                }
            }
            current(conn, &run.id, scope, &step.id)?.ok_or_else(|| AppError::new("database", "The loop's job is gone"))?
        }
    };
    if job.state != "running" {
        return Ok(status_of(&job.state));
    }

    let count = job.data.as_deref().and_then(|d| serde_json::from_str::<Vec<Value>>(d).ok()).map_or(0, |v| v.len());
    let mut statuses: Vec<Option<Status>> = vec![None; count];
    for (i, status) in statuses.iter_mut().enumerate() {
        let s = item_scope(scope, &step.id, i);
        if started(conn, &run.id, &s)? {
            *status = Some(block(conn, run, &step.steps, &s, out)?);
        }
    }
    let busy = |statuses: &[Option<Status>]| statuses.iter().filter(|s| **s == Some(Status::Busy)).count();
    let has = |statuses: &[Option<Status>], what: Status| statuses.contains(&Some(what));
    let stopping = |statuses: &[Option<Status>]| has(statuses, Status::Failed) && step.on_item_failure == ItemFailure::Stop;
    for i in 0..count {
        if statuses[i].is_some() {
            continue;
        }
        if stopping(&statuses) || has(&statuses, Status::Interrupted) || busy(&statuses) >= step.parallel as usize {
            break;
        }
        statuses[i] = Some(block(conn, run, &step.steps, &item_scope(scope, &step.id, i), out)?);
    }

    if busy(&statuses) > 0 {
        return Ok(Status::Busy);
    }
    if has(&statuses, Status::Interrupted) {
        return Ok(Status::Interrupted);
    }
    if stopping(&statuses) {
        let failed = statuses.iter().position(|s| *s == Some(Status::Failed)).unwrap_or(0) + 1;
        let why = format!("Item {failed} failed");
        end_job(conn, &job.id, Ended { error: Some(&why), ..Ended::new("failed") })?;
        activity(conn, &run.id, Some(&job.id), "job.failed", &why)?;
        return Ok(Status::Failed);
    }
    if statuses.iter().any(Option::is_none) {
        return Ok(Status::Busy);
    }
    // Each item's result is what its last step gave
    let mut results = Vec::with_capacity(count);
    for i in 0..count {
        let s = item_scope(scope, &step.id, i);
        let mut value = Value::Null;
        for inner in step.steps.iter().rev().filter(|s| !matches!(s.kind, StepKind::Condition | StepKind::Switch)) {
            if let Some(j) = current(conn, &run.id, &s, &inner.id)? {
                value = value_of(&j);
                break;
            }
        }
        results.push(value);
    }
    let failed = statuses.iter().filter(|s| **s == Some(Status::Failed)).count();
    end_job(conn, &job.id, Ended { output: Some(&Value::Array(results).to_string()), ..Ended::new("done") })?;
    let detail = format!("{}: {count} items{}", label(&step.id, scope), if failed > 0 { format!(", {failed} failed") } else { String::new() });
    activity(conn, &run.id, Some(&job.id), "loop.done", &detail)?;
    Ok(Status::Done)
}

/// Moves the run on as far as it can go, and sets its state from where it got. A run launched by another
/// run's step that ends here ends that step, and its run moves on in turn.
pub fn drive(conn: &Connection, run_id: &str, out: &mut Out) -> Result<()> {
    drive_run(conn, run_id, out, true)
}

/// `up` false: the run that launched this one is being driven right now, and settles its step itself.
fn drive_run(conn: &Connection, run_id: &str, out: &mut Out, up: bool) -> Result<()> {
    let run = load_run(conn, run_id)?;
    if !is_active(&run.state) {
        return Ok(());
    }
    match block(conn, &run, &run.wf.steps, "", out)? {
        Status::Done => {
            activity(conn, &run.id, None, "run.passed", "")?;
            set_run_state(conn, &run.id, "passed")?;
            super::triggers::after_ended(conn, &run, "passed", out)?;
        }
        Status::Failed => {
            set_run_state(conn, &run.id, "failed")?;
            super::triggers::after_ended(conn, &run, "failed", out)?;
        }
        Status::Interrupted => {
            expire_approvals(conn, &run.id, None, false)?;
            set_run_state(conn, &run.id, "interrupted")?;
        }
        Status::Busy => return refresh_waiting(conn, &run.id),
    }
    if up {
        to_parent(conn, run_id, out)?;
        wake_queued(conn, out)?;
    }
    Ok(())
}

// ---- Launching another workflow ----

/// What a new run is, from the local API or from a launch step.
pub struct NewRun<'a> {
    pub wf: &'a Workflow,
    pub ticket_key: &'a str,
    pub ticket_title: &'a str,
    pub ticket_url: &'a str,
    /// What a run started by LeafDiff works on, instead of a ticket
    pub pull_request: Option<&'a super::PullRequestRef>,
    /// Already resolved (see `worktree_folder`)
    pub folder: &'a str,
    pub started_by: &'a str,
    pub request: Option<&'a str>,
    /// The launch step's job, for a run launched by another run
    pub parent_job: Option<&'a str>,
    /// The run at the top of that chain
    pub root_run: Option<&'a str>,
    /// For a run started after another one ended: that run
    pub after_run: Option<&'a str>,
}

/// Writes a new run, within its workflow's limit of runs at once. It isn't driven yet.
pub fn create_run(conn: &Connection, n: NewRun) -> Result<String> {
    let wf = n.wf;
    let active: u32 = conn.query_row(
        "SELECT count(*) FROM runs WHERE workflow_id = ?1 AND state IN ('running', 'waiting')",
        [&wf.id],
        |r| r.get(0),
    )?;
    if active >= wf.max_parallel_runs {
        return Err(AppError::new("busy", format!("{} already has {active} run(s) going, its limit", wf.name)));
    }
    let number: i64 =
        conn.query_row("SELECT coalesce(max(number), 0) + 1 FROM runs WHERE workflow_id = ?1", [&wf.id], |r| r.get(0))?;
    let id = new_id();
    let snapshot = serde_json::to_string(wf).expect("serializable");
    conn.execute(
        &format!(
            "INSERT INTO runs (id, workflow_id, workflow_name, workflow_json, number, ticket_key, ticket_title,
             ticket_url, folder, started_by, state, started_at, request, parent_job, root_run, after_run, pr_key,
             pull_request)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'running', {NOW}, ?11, ?12, ?13, ?14, ?15, ?16)"
        ),
        params![
            id,
            wf.id,
            wf.name,
            snapshot,
            number,
            n.ticket_key,
            n.ticket_title,
            n.ticket_url,
            n.folder,
            n.started_by,
            n.request,
            n.parent_job,
            n.root_run,
            n.after_run,
            n.pull_request.map(|p| p.key()),
            n.pull_request.map(|p| serde_json::to_string(p).expect("serializable"))
        ],
    )?;
    activity(conn, &id, None, "run.started", &format!("{} #{number} by {}", wf.name, n.started_by))?;
    Ok(id)
}

/// The launch step's job that started this run, and that job's run.
fn parent_of(conn: &Connection, run_id: &str) -> Result<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT j.id, j.run_id FROM runs r JOIN jobs j ON j.id = r.parent_job WHERE r.id = ?1",
            [run_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// The workflows of this run and of the runs that launched it, up the chain.
fn chain(conn: &Connection, run_id: &str) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    let mut at = Some(run_id.to_string());
    while let Some(run) = at.take() {
        ids.push(conn.query_row("SELECT workflow_id FROM runs WHERE id = ?1", [&run], |r| r.get(0))?);
        // A workflow is in a chain once, so it is short; the cap only guards against a broken database
        at = parent_of(conn, &run)?.map(|(_, parent_run)| parent_run).filter(|_| ids.len() < 50);
    }
    Ok(ids)
}

/// The ticket a launch step's run works on: the step's `ticket` (`SIS-301`, or `SIS-301 Its title`), else the run's.
struct Target {
    key: String,
    title: String,
    url: String,
}

fn target_ticket(conn: &Connection, run: &RunRow, step: &Step, scope: &str) -> std::result::Result<Target, String> {
    let own = || Target { key: run.ticket_key.clone(), title: run.ticket_title.clone(), url: run.ticket_url.clone() };
    let Some(template) = step.ticket.as_deref() else { return Ok(own()) };
    let text = render(conn, run, scope, template);
    let text = text.trim();
    let (key, title) = match text.split_once(char::is_whitespace) {
        Some((key, title)) => (key, title.trim()),
        None => (text, ""),
    };
    let key = key.trim_end_matches(':');
    if !super::valid_issue_key(key) {
        return Err(format!("The ticket \"{text}\" doesn't start with a key like ABC-123"));
    }
    if key == run.ticket_key {
        return Ok(own());
    }
    if !run.has_ticket() {
        // No Jira link to make this one's from
        let title = if title.is_empty() { key.to_string() } else { title.to_string() };
        return Ok(Target { key: key.to_string(), title, url: String::new() });
    }
    Ok(Target {
        key: key.to_string(),
        title: if title.is_empty() { key.to_string() } else { title.to_string() },
        // The same Jira, another issue
        url: if run.ticket_url.contains(&run.ticket_key) { run.ticket_url.replace(&run.ticket_key, key) } else { String::new() },
    })
}

/// A launch step's run: started, or the workflow is at its limit of runs at once.
enum Child {
    Started(String),
    Full(String),
}

/// Starts the step's workflow on `ticket`, in `folder`; the step's input, when given, is what that run is asked.
#[allow(clippy::too_many_arguments)]
fn start_child(
    conn: &Connection,
    run: &RunRow,
    step: &Step,
    scope: &str,
    job_id: &str,
    ticket: &Target,
    folder: &str,
    out: &Out,
) -> std::result::Result<Child, String> {
    let target = step.launch.as_deref().unwrap_or_default();
    let list = crate::workflow::load_all(&out.workflows_dir).map_err(|e| format!("The workflows can't be read: {e}"))?;
    let Some(wf) = list.workflows.into_iter().find(|w| w.id == target) else {
        return Err(format!("There is no workflow `{target}`, or its file has a problem"));
    };
    if chain(conn, &run.id).map_err(|e| e.message)?.contains(&wf.id) {
        return Err(format!("{} is already running further up this chain: it would launch itself", wf.name));
    }
    let request = step
        .input
        .as_deref()
        .map(|t| render(conn, run, scope, t))
        .or_else(|| run.request.clone())
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty());
    if wf.for_requests && request.is_none() {
        return Err(format!("{} runs what it is asked: give the step an input", wf.name));
    }
    // On the same ticket it is part of this run's chain (one row in Tracket); on another, the top of its own
    let root: Option<String> = if ticket.key == run.ticket_key {
        Some(
            conn.query_row("SELECT coalesce(root_run, id) FROM runs WHERE id = ?1", [&run.id], |r| r.get(0))
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    let by = format!("{} #{}", run.wf.name, run.number);
    let created = create_run(
        conn,
        NewRun {
            wf: &wf,
            ticket_key: &ticket.key,
            ticket_title: &ticket.title,
            ticket_url: &ticket.url,
            // On the same subject: the same pull request, if it is one
            pull_request: if ticket.key == run.ticket_key { run.pull_request.as_ref() } else { None },
            folder,
            started_by: &by,
            request: request.as_deref(),
            parent_job: Some(job_id),
            root_run: root.as_deref(),
            after_run: None,
        },
    );
    match created {
        Ok(child) => Ok(Child::Started(child)),
        Err(e) if e.kind == "busy" => Ok(Child::Full(e.message)),
        Err(e) => Err(e.message),
    }
}

fn fail_job(conn: &Connection, run_id: &str, job_id: &str, why: &str) -> Result<Status> {
    end_job(conn, job_id, Ended { error: Some(why), ..Ended::new("failed") })?;
    activity(conn, run_id, Some(job_id), "job.failed", why)?;
    Ok(Status::Failed)
}

// ---- Script steps ----

/// A script step: its process runs once this change is saved (`Out::scripts`), and `script_ended` ends the job.
/// Its `env` and `input` are filled in here; its text never is.
fn start_script(conn: &Connection, run: &RunRow, step: &Step, scope: &str, out: &mut Out) -> Result<Status> {
    let job_id = insert_job(conn, &run.id, scope, &step.id, "script", "running")?;
    let Some(script) = &step.script else {
        return fail_job(conn, &run.id, &job_id, "The step has no script");
    };
    let env = script.env.iter().map(|(k, v)| (k.clone(), render(conn, run, scope, v))).collect();
    let input = step.input.as_deref().map(|t| render(conn, run, scope, t));
    activity(conn, &run.id, Some(&job_id), "job.started", &label(&step.id, scope))?;
    out.scripts.push(ScriptStart {
        job_id,
        run_id: run.id.clone(),
        step: step.id.clone(),
        cwd: run.folder.clone(),
        shell: script.shell,
        text: script.run.clone(),
        input,
        env,
        minutes: script.minutes.unwrap_or(SCRIPT_MINUTES),
    });
    Ok(Status::Busy)
}

/// A script's process ended. Whatever its exit code, the step is done and gives it, with what it printed, to the
/// steps after it: a condition decides what a non-zero code means. Only a script that couldn't start or ran out of
/// time fails. Ignored when the job no longer waits for it (stopped, cancelled, redone).
pub fn script_ended(conn: &Connection, job_id: &str, end: ScriptEnd, out: &mut Out) -> Result<()> {
    let Some(j) = job(conn, job_id)?.filter(|j| j.state == "running" && !j.superseded) else { return Ok(()) };
    let data = serde_json::json!({ "exit_code": end.exit_code, "stdout": end.stdout, "stderr": end.stderr });
    match &end.error {
        Some(why) => {
            end_job(conn, job_id, Ended { error: Some(why), data: Some(&data), ..Ended::new("failed") })?;
            activity(conn, &j.run_id, Some(job_id), "job.failed", why)?;
        }
        None => {
            end_job(conn, job_id, Ended { output: Some(&end.stdout), data: Some(&data), ..Ended::new("done") })?;
            activity(conn, &j.run_id, Some(job_id), "script.ended", &format!("{}: exit code {}", label(&j.step_id, &j.scope), end.exit_code))?;
        }
    }
    drive(conn, &j.run_id, out)
}

/// At start: no script runs any more, so the ones that ran when Sprocket closed are interrupted, with their runs.
/// Not when only the agent host stops: scripts don't run there.
pub fn interrupt_scripts(conn: &Connection, why: &str) -> Result<()> {
    let mut stmt = conn.prepare("SELECT id, run_id FROM jobs WHERE kind = 'script' AND state = 'running'")?;
    let running: Vec<(String, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    for (job_id, run_id) in running {
        end_job(conn, &job_id, Ended { error: Some(why), ..Ended::new("interrupted") })?;
        activity(conn, &run_id, Some(&job_id), "job.interrupted", why)?;
        let state: String = conn.query_row("SELECT state FROM runs WHERE id = ?1", [&run_id], |r| r.get(0))?;
        if is_active(&state) {
            expire_approvals(conn, &run_id, None, false)?;
            activity(conn, &run_id, None, "run.interrupted", why)?;
            set_run_state(conn, &run_id, "interrupted")?;
        }
    }
    Ok(())
}

/// A launch step: its run starts, and the step waits for it. On another ticket, that ticket's worktree is made first,
/// after this change is saved (`Out::prepare`, then `prepared`). At its workflow's limit of runs, the step waits
/// (`queued`) and tries again when a run ends. `queued`: the step's job, waiting for a place.
fn launch(conn: &Connection, run: &RunRow, step: &Step, scope: &str, queued: Option<&Job>, out: &mut Out) -> Result<Status> {
    let job_id = match queued {
        Some(j) => j.id.clone(),
        None => insert_job(conn, &run.id, scope, &step.id, "launch", "running")?,
    };
    let ticket = match target_ticket(conn, run, step, scope) {
        Ok(t) => t,
        Err(why) => return fail_job(conn, &run.id, &job_id, &why),
    };
    if ticket.key != run.ticket_key {
        // Git can take a while: not while the database is held
        conn.execute("UPDATE jobs SET state = 'preparing' WHERE id = ?1", [&job_id])?;
        activity(conn, &run.id, Some(&job_id), "launch.preparing", &format!("{}: {}", label(&step.id, scope), ticket.key))?;
        out.prepare.push(Prepare { job_id, from: run.folder.clone(), key: ticket.key });
        return Ok(Status::Busy);
    }
    start_in(conn, run, step, scope, &job_id, &ticket, &run.folder.clone(), out)
}

#[allow(clippy::too_many_arguments)]
fn start_in(conn: &Connection, run: &RunRow, step: &Step, scope: &str, job_id: &str, ticket: &Target, folder: &str, out: &mut Out) -> Result<Status> {
    match start_child(conn, run, step, scope, job_id, ticket, folder, out) {
        Ok(Child::Started(child)) => {
            conn.execute("UPDATE jobs SET state = 'running' WHERE id = ?1", [job_id])?;
            let (name, number): (String, i64) =
                conn.query_row("SELECT workflow_name, number FROM runs WHERE id = ?1", [&child], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let on = if ticket.key == run.ticket_key { String::new() } else { format!(" on {}", ticket.key) };
            activity(conn, &run.id, Some(job_id), "launch.started", &format!("{}: {name} #{number}{on}", label(&step.id, scope)))?;
            // It may end at once (only conditions, or the agent host is away): this run is being driven, so the
            // step is settled here rather than from the launched run
            drive_run(conn, &child, out, false)?;
            settle(conn, job_id, &child)
        }
        Ok(Child::Full(why)) => {
            let was: String = conn.query_row("SELECT state FROM jobs WHERE id = ?1", [job_id], |r| r.get(0))?;
            if was != "queued" {
                conn.execute("UPDATE jobs SET state = 'queued' WHERE id = ?1", [job_id])?;
                activity(conn, &run.id, Some(job_id), "launch.queued", &why)?;
            }
            Ok(Status::Busy)
        }
        Err(why) => fail_job(conn, &run.id, job_id, &why),
    }
}

/// A ticket's worktree to make for a launch step, once the change that asked for it is saved.
pub struct Prepare {
    pub job_id: String,
    /// The launching run's folder: the new worktree is in the same repository
    pub from: String,
    pub key: String,
}

/// The worktree for a launch step's ticket is ready (or couldn't be made): its run starts there.
pub fn prepared(conn: &Connection, job_id: &str, folder: std::result::Result<String, String>, out: &mut Out) -> Result<()> {
    // Cancelled, or redone, meanwhile
    let Some(j) = job(conn, job_id)?.filter(|j| j.state == "preparing" && !j.superseded) else { return Ok(()) };
    let run = load_run(conn, &j.run_id)?;
    if !is_active(&run.state) {
        return Ok(());
    }
    let Some(place) = run.wf.find(&j.step_id) else { return Ok(()) };
    match folder.and_then(|folder| target_ticket(conn, &run, place.step, &j.scope).map(|t| (folder, t))) {
        Ok((folder, ticket)) => {
            start_in(conn, &run, place.step, &j.scope, job_id, &ticket, &folder, out)?;
        }
        Err(why) => {
            fail_job(conn, &run.id, job_id, &format!("The ticket's worktree: {why}"))?;
        }
    }
    drive(conn, &run.id, out)
}

/// A run ended, so a workflow may have room again: the launch steps waiting for one try again.
pub fn wake_queued(conn: &Connection, out: &mut Out) -> Result<()> {
    let mut stmt = conn.prepare("SELECT DISTINCT run_id FROM jobs WHERE kind = 'launch' AND state = 'queued' AND superseded = 0")?;
    let runs: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for run_id in runs {
        drive(conn, &run_id, out)?;
    }
    Ok(())
}

/// What a run gives the step that launched it: what its last step gave, as text.
fn run_result(conn: &Connection, run_id: &str) -> Result<String> {
    let run = load_run(conn, run_id)?;
    for step in run.wf.steps.iter().rev().filter(|s| !matches!(s.kind, StepKind::Condition | StepKind::Switch)) {
        if let Some(j) = current(conn, run_id, "", &step.id)? {
            return Ok(expr::to_text(&value_of(&j)));
        }
    }
    Ok(String::new())
}

/// Ends the launch step from the state of its run, once that run has ended.
fn settle(conn: &Connection, job_id: &str, child: &str) -> Result<Status> {
    let Some(j) = job(conn, job_id)? else { return Ok(Status::Failed) };
    if !is_active(&j.state) {
        return Ok(status_of(&j.state));
    }
    let (state, name, number): (String, String, i64) =
        conn.query_row("SELECT state, workflow_name, number FROM runs WHERE id = ?1", [child], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let which = format!("{name} #{number}");
    match state.as_str() {
        "running" | "waiting" => Ok(Status::Busy),
        "passed" => {
            let result = run_result(conn, child)?;
            end_job(conn, job_id, Ended { output: Some(&result), ..Ended::new("done") })?;
            activity(conn, &j.run_id, Some(job_id), "job.done", &label(&j.step_id, &j.scope))?;
            Ok(Status::Done)
        }
        "interrupted" => {
            let why = format!("{which} was interrupted");
            end_job(conn, job_id, Ended { error: Some(&why), ..Ended::new("interrupted") })?;
            activity(conn, &j.run_id, Some(job_id), "job.interrupted", &why)?;
            Ok(Status::Interrupted)
        }
        other => {
            let why = if other == "cancelled" { format!("{which} was cancelled") } else { format!("{which} failed") };
            end_job(conn, job_id, Ended { error: Some(&why), ..Ended::new("failed") })?;
            activity(conn, &j.run_id, Some(job_id), "job.failed", &why)?;
            Ok(Status::Failed)
        }
    }
}

/// A launched run has ended: the step that launched it ends too, and its run moves on.
pub fn to_parent(conn: &Connection, run_id: &str, out: &mut Out) -> Result<()> {
    let Some((job_id, parent_run)) = parent_of(conn, run_id)? else { return Ok(()) };
    if job(conn, &job_id)?.is_none_or(|j| !is_active(&j.state)) {
        return Ok(());
    }
    if settle(conn, &job_id, run_id)? == Status::Busy {
        return Ok(());
    }
    drive(conn, &parent_run, out)
}

/// A launched run goes on again (it, or a step of it, was retried): the steps that launched it, and their runs,
/// are running again, up the chain.
fn reopen_parent(conn: &Connection, run_id: &str) -> Result<()> {
    let mut at = run_id.to_string();
    while let Some((job_id, parent_run)) = parent_of(conn, &at)? {
        let reopened = conn.execute(
            "UPDATE jobs SET state = 'running', error = NULL, ended_at = NULL
             WHERE id = ?1 AND superseded = 0 AND state IN ('failed', 'interrupted')",
            [&job_id],
        )?;
        if reopened == 0 {
            break;
        }
        let step: (String, String) = conn.query_row("SELECT step_id, scope FROM jobs WHERE id = ?1", [&job_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        activity(conn, &parent_run, Some(&job_id), "job.retried", &label(&step.0, &step.1))?;
        let state: String = conn.query_row("SELECT state FROM runs WHERE id = ?1", [&parent_run], |r| r.get(0))?;
        if matches!(state.as_str(), "failed" | "interrupted") {
            set_run_state(conn, &parent_run, "running")?;
        }
        at = parent_run;
    }
    Ok(())
}

/// Stops a run, and the runs its launch steps started.
pub fn cancel(conn: &Connection, run_id: &str, by: &str, out: &mut Out) -> Result<()> {
    let mut stmt = conn.prepare(
        "SELECT id FROM jobs WHERE run_id = ?1 AND kind IN ('agent', 'action', 'ask', 'member', 'chat') AND state IN ('running', 'waiting')",
    )?;
    let running: Vec<String> = stmt.query_map([run_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for job_id in running {
        out.messages.push(CoreMessage::JobStop { job_id });
    }
    let mut stmt = conn.prepare("SELECT id FROM jobs WHERE run_id = ?1 AND kind = 'script' AND state = 'running'")?;
    let scripts: Vec<String> = stmt.query_map([run_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    out.kill_scripts.extend(scripts);
    conn.execute(
        &format!(
            "UPDATE jobs SET state = 'stopped', ended_at = {NOW} WHERE run_id = ?1 AND state IN ('running', 'waiting', 'queued', 'preparing')"
        ),
        [run_id],
    )?;
    expire_approvals(conn, run_id, None, true)?;
    activity(conn, run_id, None, "run.cancelled", by)?;
    set_run_state(conn, run_id, "cancelled")?;
    let mut stmt = conn.prepare(
        "SELECT r.id FROM runs r JOIN jobs j ON j.id = r.parent_job
         WHERE j.run_id = ?1 AND r.state IN ('running', 'waiting', 'interrupted')",
    )?;
    let launched: Vec<String> = stmt.query_map([run_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for child in launched {
        cancel(conn, &child, by, out)?;
    }
    // Cancelled by itself, not with the run above it: the step that launched it fails
    to_parent(conn, run_id, out)
}

/// Stops one agent of a run, whoever else works: its job is interrupted, as if Sprocket had closed under it, so
/// neither its step's retries nor its "on failure" apply, and Retry resumes its session. The run goes on while other
/// jobs work, then shows as interrupted. A talk after a step only ends; its run never waited for it.
pub fn stop_job(conn: &Connection, job: &Job, by: &str, out: &mut Out) -> Result<()> {
    if job.kind == "script" {
        out.kill_scripts.push(job.id.clone());
    } else {
        out.messages.push(CoreMessage::JobStop { job_id: job.id.clone() });
    }
    super::colleagues::stop_asks_of(conn, &job.id, out)?;
    expire_approvals(conn, &job.run_id, Some(&job.id), false)?;
    let why = format!("Stopped by {by}");
    if job.kind == "chat" {
        end_job(conn, &job.id, Ended { error: Some(&why), ..Ended::new("stopped") })?;
        activity(conn, &job.run_id, Some(&job.id), "talk.failed", &why)?;
        return refresh_waiting(conn, &job.run_id);
    }
    end_job(conn, &job.id, Ended { error: Some(&why), ..Ended::new("interrupted") })?;
    activity(conn, &job.run_id, Some(&job.id), "job.interrupted", &format!("{}: {why}", label(&job.step_id, &job.scope)))?;
    drive(conn, &job.run_id, out)
}

// ---- Going back ----

/// The jobs of these steps, in `scope` and the loop items under it, no longer count.
fn supersede(conn: &Connection, run_id: &str, scope: &str, steps: &[&Step]) -> Result<()> {
    fn ids<'a>(step: &'a Step, out: &mut Vec<&'a str>) {
        out.push(&step.id);
        step.children().for_each(|c| ids(c, out));
    }
    let mut all = Vec::new();
    steps.iter().for_each(|s| ids(s, &mut all));
    for id in all {
        conn.execute(
            "UPDATE jobs SET superseded = 1 WHERE run_id = ?1 AND step_id = ?2 AND superseded = 0 AND substr(scope, 1, length(?3)) = ?3",
            params![run_id, id, scope],
        )?;
    }
    Ok(())
}

/// A rejected gate with `onReject`: the steps from the target to the gate are redone, the target first,
/// told why.
pub fn send_back(conn: &Connection, run: &RunRow, gate: &Job, feedback: String, out: &mut Out) -> Result<bool> {
    let Some(place) = run.wf.find(&gate.step_id) else { return Ok(false) };
    let Some(target) = place.step.on_reject.as_deref() else { return Ok(false) };
    let Some(from) = place.block.iter().position(|s| s.id == target) else { return Ok(false) };
    let redo: Vec<&Step> = place.block[from..=place.index].iter().collect();
    supersede(conn, &run.id, &gate.scope, &redo)?;
    start_step(conn, run, &place.block[from], &gate.scope, Some(feedback), None, out)?;
    Ok(true)
}

/// Runs a failed or interrupted job again, with the other interrupted ones of its run: an agent resumes
/// its session when it has one; a condition or loop is worked out again.
pub fn retry(conn: &Connection, run: &RunRow, job: &Job, out: &mut Out) -> Result<()> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {JOB_COLUMNS} FROM jobs WHERE run_id = ?1 AND superseded = 0 AND state = 'interrupted' AND id != ?2 AND kind NOT IN ('ask', 'member', 'chat')"
    ))?;
    let others: Vec<Job> = stmt.query_map([&run.id, &job.id], job_from_row)?.collect::<rusqlite::Result<_>>()?;
    set_run_state(conn, &run.id, "running")?;
    reopen_parent(conn, &run.id)?;
    for j in std::iter::once(job).chain(&others) {
        let Some(place) = run.wf.find(&j.step_id) else { continue };
        if j.kind == "launch" && retry_launched(conn, j, out)? {
            continue;
        }
        activity(conn, &run.id, Some(&j.id), "job.retried", &label(&j.step_id, &j.scope))?;
        if j.kind == "team" {
            // A team goes on: its members resume their sessions
            super::team::resume(conn, run, j, "You were interrupted. Pick up where you left off: read the board to catch up.", out)?;
            continue;
        }
        let what: Vec<&Step> = if j.kind == "loop" { vec![place.step] } else { Vec::new() };
        supersede(conn, &run.id, &j.scope, &what)?;
        conn.execute("UPDATE jobs SET superseded = 1 WHERE id = ?1", [&j.id])?;
        // The loops around it, failed because of it, go on again
        let parts = scope_parts(&j.scope);
        for (level, (loop_id, _)) in parts.iter().enumerate() {
            conn.execute(
                "UPDATE jobs SET state = 'running', error = NULL, ended_at = NULL
                 WHERE run_id = ?1 AND scope = ?2 AND step_id = ?3 AND superseded = 0 AND state = 'failed'",
                params![run.id, scope_prefix(&j.scope, level), loop_id],
            )?;
        }
        if matches!(j.kind.as_str(), "agent" | "action" | "approval" | "script") {
            start_step(conn, run, place.step, &j.scope, None, j.session.clone(), out)?;
            if j.session.is_some() {
                super::findings::carry_over(conn, &run.id, j)?;
            }
        }
    }
    drive(conn, &run.id, out)
}

/// A launch step retried: the run it launched goes on from its failed or interrupted step, rather than a second
/// run starting. False when there is nothing to go on with (it never started, or was cancelled): it starts anew.
fn retry_launched(conn: &Connection, launch: &Job, out: &mut Out) -> Result<bool> {
    let child: Option<String> = conn
        .query_row(
            "SELECT id FROM runs WHERE parent_job = ?1 AND state IN ('failed', 'interrupted') ORDER BY rowid DESC LIMIT 1",
            [&launch.id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(child) = child else { return Ok(false) };
    let stopped = conn
        .query_row(
            &format!(
                "SELECT {JOB_COLUMNS} FROM jobs WHERE run_id = ?1 AND superseded = 0 AND state IN ('failed', 'interrupted', 'rejected')
                 AND kind NOT IN ('ask', 'member', 'chat') ORDER BY rowid DESC LIMIT 1"
            ),
            [&child],
            job_from_row,
        )
        .optional()?;
    let Some(stopped) = stopped else { return Ok(false) };
    // Reopens this launch step too (reopen_parent)
    retry(conn, &load_run(conn, &child)?, &stopped, out)?;
    Ok(true)
}

// ---- What the host says ----

pub fn on_host_message(conn: &Connection, message: HostMessage, out: &mut Out) -> Result<()> {
    match message {
        HostMessage::JobStarted { job_id, sdk_session_id } => {
            conn.execute("UPDATE jobs SET sdk_session_id = ?2 WHERE id = ?1", [&job_id, &sdk_session_id])?;
        }
        HostMessage::JobMessage { job_id, message } => {
            conn.execute(
                &format!("INSERT INTO messages (job_id, seq, body, at) SELECT ?1, coalesce(max(seq), 0) + 1, ?2, {NOW} FROM messages WHERE job_id = ?1"),
                params![job_id, message.to_string()],
            )?;
        }
        HostMessage::ToolAsk { ask_id, job_id, tool_name, input } => {
            let Some(j) = job(conn, &job_id)? else { return Ok(()) };
            if !is_active(&j.state) {
                return Ok(());
            }
            // Allowed always by someone, for this step of this workflow: answered without asking again
            // Never on a pull request: there nothing but reading runs without asking, whatever a rule says
            let (workflow_id, pr_key) = conn.query_row("SELECT workflow_id, pr_key FROM runs WHERE id = ?1", [&j.run_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))?;
            if pr_key.is_none() && super::approvals::allows(conn, &workflow_id, j.step_id.trim_end_matches("~you"), &tool_name, &input)? {
                out.messages.push(CoreMessage::ToolAnswer { ask_id, behavior: crate::host::protocol::Behavior::Allow, message: None });
                activity(conn, &j.run_id, Some(&job_id), "tool.auto", &tool_name)?;
                return Ok(());
            }
            conn.execute(
                &format!(
                    "INSERT INTO approvals (id, kind, run_id, job_id, summary, state, ask_id, tool_name, input, created_at)
                     VALUES (?1, 'tool', ?2, ?3, ?4, 'pending', ?5, ?4, ?6, {NOW})"
                ),
                params![new_id(), j.run_id, job_id, tool_name, ask_id, input.to_string()],
            )?;
            conn.execute("UPDATE jobs SET state = 'waiting' WHERE id = ?1", [&job_id])?;
            activity(conn, &j.run_id, Some(&job_id), "tool.asked", &tool_name)?;
            refresh_waiting(conn, &j.run_id)?;
        }
        HostMessage::JobEnded { job_id, result, output, cost_usd, error, data } => {
            let Some(j) = job(conn, &job_id)? else { return Ok(()) };
            if !is_active(&j.state) {
                // Stopped by a cancel, or already interrupted: keep that, but record what it cost
                conn.execute("UPDATE jobs SET cost_usd = coalesce(?2, cost_usd) WHERE id = ?1", params![job_id, cost_usd])?;
                return Ok(());
            }
            expire_approvals(conn, &j.run_id, Some(&job_id), false)?;
            if j.kind == "member" {
                let outcome = if result == "success" { Ok(output.as_deref()) } else { Err(error.as_deref().unwrap_or(result.as_str())) };
                super::team::on_member_ended(conn, &j, outcome, cost_usd, out)?;
                return drive(conn, &j.run_id, out);
            }
            if j.kind == "ask" {
                // A colleague's answer goes back to the agent that asked; the run doesn't move on
                if result == "success" {
                    end_job(conn, &job_id, Ended { output: output.as_deref(), cost: cost_usd, ..Ended::new("done") })?;
                    activity(conn, &j.run_id, Some(&job_id), "job.done", "answered")?;
                    super::colleagues::on_answered(conn, &j, Ok(output.as_deref().unwrap_or("(no answer)")), out)?;
                } else {
                    let why = error.unwrap_or(result);
                    end_job(conn, &job_id, Ended { error: Some(&why), cost: cost_usd, ..Ended::new("failed") })?;
                    activity(conn, &j.run_id, Some(&job_id), "job.failed", &why)?;
                    super::colleagues::on_answered(conn, &j, Err(why.as_str()), out)?;
                }
                return refresh_waiting(conn, &j.run_id);
            }
            super::colleagues::stop_asks_of(conn, &job_id, out)?;
            if j.kind == "chat" {
                // A talk after the step: it ends, the run doesn't move
                if result == "success" {
                    end_job(conn, &job_id, Ended { output: output.as_deref(), cost: cost_usd, ..Ended::new("done") })?;
                    activity(conn, &j.run_id, Some(&job_id), "talk.answered", "")?;
                } else {
                    let why = error.unwrap_or(result);
                    end_job(conn, &job_id, Ended { error: Some(&why), cost: cost_usd, ..Ended::new(if why == "stopped" { "stopped" } else { "failed" }) })?;
                    activity(conn, &j.run_id, Some(&job_id), "talk.failed", &why)?;
                }
                return refresh_waiting(conn, &j.run_id);
            }
            let name = label(&j.step_id, &j.scope);
            if result == "success" {
                // A JSON output may come with no text: show the JSON
                let text = output.filter(|o| !o.trim().is_empty()).or_else(|| data.as_ref().map(expr::to_text));
                end_job(conn, &job_id, Ended { output: text.as_deref(), cost: cost_usd, data: data.as_ref(), ..Ended::new("done") })?;
                activity(conn, &j.run_id, Some(&job_id), "job.done", &name)?;
            } else {
                let why = error.unwrap_or(result);
                end_job(conn, &job_id, Ended { error: Some(&why), cost: cost_usd, ..Ended::new("failed") })?;
                activity(conn, &j.run_id, Some(&job_id), "job.failed", &why)?;
            }
            drive(conn, &j.run_id, out)?;
        }
        HostMessage::JobSayMissed { job_id, text } => {
            super::talk::on_missed(conn, &job_id, &text, out)?;
        }
        HostMessage::BoardPost { request_id, job_id, message, to } => {
            super::board::on_post(conn, request_id, &job_id, &message, to.as_deref(), out)?;
        }
        HostMessage::BoardRead { request_id, job_id, since } => {
            super::board::on_read(conn, request_id, &job_id, since, out)?;
        }
        HostMessage::FindingReport { request_id, job_id, finding } => {
            super::findings::on_report(conn, request_id, &job_id, finding, out)?;
        }
        HostMessage::BoardWait { request_id, job_id } => {
            super::board::on_wait(conn, request_id, &job_id, out)?;
        }
        HostMessage::TeamFinish { request_id, job_id, summary } => {
            super::team::on_finish(conn, request_id, &job_id, &summary, out)?;
        }
        HostMessage::ColleagueAsk { request_id, job_id, agent_type, question } => {
            super::colleagues::on_ask(conn, request_id, &job_id, &agent_type, &question, out)?;
            refresh_waiting(conn, &steps_run_of(conn, &job_id)?)?;
        }
        // Handled by the host supervisor
        HostMessage::ReviewEnded { review_id, result, data, cost_usd, error } => {
            super::review::ended(conn, &review_id, &result, data.as_ref(), cost_usd, error.as_deref())?;
        }
        HostMessage::Ready { .. } | HostMessage::Error { .. } => {}
    }
    Ok(())
}

/// Agent jobs that were running are gone: they become Interrupted, and so do their runs.
/// Gates are kept: nothing was holding them open.
pub fn interrupt_all(conn: &Connection, why: &str) -> Result<()> {
    // A talk after a step is cut off; its run goes on as it was
    conn.execute(
        &format!("UPDATE jobs SET state = 'interrupted', error = ?1, ended_at = {NOW} WHERE kind = 'chat' AND state IN ('running', 'waiting')"),
        [why],
    )?;
    let mut stmt = conn.prepare("SELECT id, run_id FROM jobs WHERE kind IN ('agent', 'action', 'ask', 'member') AND state IN ('running', 'waiting')")?;
    let jobs: Vec<(String, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    for (job_id, run_id) in &jobs {
        activity(conn, run_id, Some(job_id), "job.interrupted", why)?;
    }
    let mut runs: Vec<String> = jobs.into_iter().map(|(_, run_id)| run_id).collect();
    runs.sort();
    runs.dedup();
    conn.execute(
        &format!(
            "UPDATE jobs SET state = 'interrupted', error = ?1, ended_at = {NOW}
             WHERE kind IN ('agent', 'action', 'ask', 'member') AND state IN ('running', 'waiting')"
        ),
        [why],
    )?;
    // A team whose members were cut off is interrupted too; nobody waits on the board any more
    conn.execute(
        &format!(
            "UPDATE jobs SET state = 'interrupted', error = ?1, ended_at = {NOW}
             WHERE kind = 'team' AND state IN ('running', 'waiting') AND id IN (SELECT parent_job FROM jobs WHERE kind = 'member' AND state = 'interrupted')"
        ),
        [why],
    )?;
    conn.execute("DELETE FROM board_waits", [])?;
    for run_id in runs {
        expire_approvals(conn, &run_id, None, false)?;
        activity(conn, &run_id, None, "run.interrupted", why)?;
        set_run_state(conn, &run_id, "interrupted")?;
    }
    // A worktree being made when the app closed is no longer coming: those launch steps are interrupted
    let mut stmt = conn.prepare("SELECT id, run_id FROM jobs WHERE kind = 'launch' AND state = 'preparing'")?;
    let preparing: Vec<(String, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    for (job_id, run_id) in preparing {
        end_job(conn, &job_id, Ended { error: Some(why), ..Ended::new("interrupted") })?;
        activity(conn, &run_id, Some(&job_id), "job.interrupted", why)?;
        let state: String = conn.query_row("SELECT state FROM runs WHERE id = ?1", [&run_id], |r| r.get(0))?;
        if is_active(&state) {
            expire_approvals(conn, &run_id, None, false)?;
            activity(conn, &run_id, None, "run.interrupted", why)?;
            set_run_state(conn, &run_id, "interrupted")?;
        }
    }
    // A run waiting on an interrupted launched run is interrupted too, up the chain
    loop {
        let mut stmt = conn.prepare(
            "SELECT j.id, j.run_id FROM jobs j JOIN runs r ON r.parent_job = j.id
             WHERE j.kind = 'launch' AND j.state IN ('running', 'waiting') AND r.state = 'interrupted'",
        )?;
        let waiting: Vec<(String, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        if waiting.is_empty() {
            break;
        }
        for (job_id, run_id) in waiting {
            end_job(conn, &job_id, Ended { error: Some(why), ..Ended::new("interrupted") })?;
            activity(conn, &run_id, Some(&job_id), "job.interrupted", why)?;
            let state: String = conn.query_row("SELECT state FROM runs WHERE id = ?1", [&run_id], |r| r.get(0))?;
            if is_active(&state) {
                expire_approvals(conn, &run_id, None, false)?;
                activity(conn, &run_id, None, "run.interrupted", why)?;
                set_run_state(conn, &run_id, "interrupted")?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod scope_tests {
    use super::*;

    #[test]
    fn reads_scopes() {
        assert_eq!(scope_parts("each[2]/files[10]/"), [("each", 2), ("files", 10)]);
        assert!(scope_parts("").is_empty());
        assert_eq!(scope_prefix("each[2]/files[10]/", 1), "each[2]/");
        assert_eq!(scope_prefix("each[2]/", 0), "");
        assert_eq!(item_scope("each[2]/", "fix", 0), "each[2]/fix[0]/");
        assert_eq!(label("fix", "each[2]/"), "fix (each 3)");
    }
}
