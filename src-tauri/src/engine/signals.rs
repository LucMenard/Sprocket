//! Signals: what went wrong for a shared agent type in its latest runs, read from what the core already stores
//! (rejected gates and tool asks, failed jobs, reviews with blocking findings, people's notes on the board).
//! Nothing is written here. See docs/adr/0003-agent-types-improve-from-their-runs.md.

use std::collections::BTreeMap;

use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::Value;

use super::steps::label;
use crate::error::Result;
use crate::workflow::{Step, Workflow};

/// How many of an agent type's latest runs are read, and how many signals it keeps
pub const RUNS_MAX: usize = 20;
pub const SIGNALS_MAX: usize = 40;
/// How many of the latest runs are looked at in all
const SCAN_RUNS: u32 = 200;
/// How much is kept of a reason, an error or findings, and of what they were about
const TEXT_MAX: usize = 600;
const CONTEXT_MAX: usize = 240;

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Signal {
    /// `gate:<approval>`, `tool:<approval>`, `job:<job>`, `review:<job>` or `note:<note>`
    pub id: String,
    /// `rejection`, `toolDenied`, `failure`, `findings` or `note`
    pub kind: &'static str,
    pub at: String,
    pub run_id: String,
    pub run_number: i64,
    pub workflow_name: String,
    /// None: a run on a folder, with no Jira ticket
    pub ticket_key: Option<String>,
    pub folder: String,
    /// The step of this agent type it concerns, as Runs labels it; none for a note to the agent type
    pub step: Option<String>,
    /// What was said, or what went wrong
    pub text: String,
    /// What it was about: the start of the rejected summary, the tool and its input, the review that found it
    pub context: Option<String>,
}

struct RunInfo {
    id: String,
    number: i64,
    workflow_name: String,
    ticket_key: String,
    folder: String,
}

struct JobRow {
    id: String,
    step_id: String,
    scope: String,
    kind: String,
    state: String,
    attempt: i64,
    output: Option<String>,
    error: Option<String>,
    data: Option<Value>,
    started_at: Option<String>,
    ended_at: Option<String>,
}

/// The signals of every shared agent type, newest first: its 20 latest runs and 40 signals at most.
pub fn all(conn: &Connection) -> Result<BTreeMap<String, Vec<Signal>>> {
    let mut stmt = conn.prepare(
        "SELECT id, number, workflow_name, workflow_json, ticket_key, folder FROM runs ORDER BY started_at DESC, rowid DESC LIMIT ?1",
    )?;
    let runs: Vec<(RunInfo, String)> = stmt
        .query_map([SCAN_RUNS], |r| {
            Ok((RunInfo { id: r.get(0)?, number: r.get(1)?, workflow_name: r.get(2)?, ticket_key: r.get(4)?, folder: r.get(5)? }, r.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;

    let mut runs_read: BTreeMap<String, usize> = BTreeMap::new();
    let mut signals: BTreeMap<String, Vec<Signal>> = BTreeMap::new();
    for (run, json) in runs {
        // A run keeps the workflow it started with, its agent types resolved
        let Ok(wf) = serde_json::from_str::<Workflow>(&json) else { continue };
        // A workflow's own agent type is another thing than the shared one of the same name
        let mut open: Vec<&str> = Vec::new();
        for agent in wf.agents.iter().filter(|a| a.shared) {
            let read = runs_read.entry(agent.id.clone()).or_default();
            *read += 1;
            if *read <= RUNS_MAX {
                open.push(&agent.id);
            }
        }
        if open.is_empty() {
            continue;
        }
        let mut found = of_run(conn, &run, &wf)?;
        found.sort_by(|a, b| b.1.at.cmp(&a.1.at));
        for (agent, signal) in found {
            if !open.contains(&agent.as_str()) {
                continue;
            }
            let list = signals.entry(agent).or_default();
            if list.len() < SIGNALS_MAX && !list.iter().any(|s| s.id == signal.id) {
                list.push(signal);
            }
        }
    }
    Ok(signals)
}

/// A run's signals, each with the agent type it is put down to.
fn of_run(conn: &Connection, run: &RunInfo, wf: &Workflow) -> Result<Vec<(String, Signal)>> {
    let jobs = jobs(conn, &run.id)?;
    let signal = |id: String, kind: &'static str, at: String, step: Option<String>, text: &str, context: Option<String>| Signal {
        id,
        kind,
        at,
        run_id: run.id.clone(),
        run_number: run.number,
        workflow_name: run.workflow_name.clone(),
        ticket_key: Some(run.ticket_key.clone()).filter(|k| !k.is_empty()),
        folder: run.folder.clone(),
        step,
        text: cut(text, TEXT_MAX),
        context: context.filter(|c| !c.is_empty()),
    };
    let mut found = Vec::new();

    for job in &jobs {
        // A job that failed. One the app interrupted, or stopped with its run, says nothing about the agent;
        // nor does a team member stopped by a stop rule, which only asks whether the team goes on
        let stop_rule = job.kind == "member" && job.error.as_deref().is_some_and(|why| super::team::limit_hit(why).is_some());
        if job.state == "failed" && works(job) && !stop_rule {
            if let Some(agent) = agent_of_job(wf, job) {
                let at = job.ended_at.clone().or_else(|| job.started_at.clone()).unwrap_or_default();
                let context = (job.attempt > 1).then(|| format!("Attempt {}", job.attempt));
                let text = job.error.as_deref().unwrap_or("Failed with no error message");
                found.push((agent, signal(format!("job:{}", job.id), "failure", at, Some(step_label(job)), text, context)));
            }
        }
        // A review that found something blocking, for the agent type whose work it read
        let blocking = job.data.as_ref().and_then(|d| d.get("blocking")).and_then(Value::as_f64).unwrap_or(0.0);
        if job.state == "done" && job.kind == "agent" && blocking > 0.0 {
            let Some(review) = wf.find(&job.step_id) else { continue };
            let findings = job.data.as_ref().and_then(|d| d.get("findings")).and_then(Value::as_str).or(job.output.as_deref()).unwrap_or_default();
            let context = format!("{} blocking, found by {}", blocking as i64, step_label(job));
            for id in steps_read(review.step.input.as_deref().unwrap_or_default()) {
                let Some(agent) = wf.find(&id).and_then(|read| agent_of_step(read.step)) else { continue };
                if Some(agent.as_str()) == review.step.agent.as_deref() {
                    continue;
                }
                let at = job.ended_at.clone().unwrap_or_default();
                found.push((agent, signal(format!("review:{}", job.id), "findings", at, Some(label(&id, &job.scope)), findings, Some(context.clone()))));
            }
        }
    }

    let mut stmt = conn.prepare(
        "SELECT id, kind, job_id, summary, tool_name, input, reason, coalesce(decided_at, created_at)
         FROM approvals WHERE run_id = ?1 AND state = 'rejected'",
    )?;
    type Rejected = (String, String, Option<String>, String, Option<String>, Option<String>, Option<String>, String);
    let rejected: Vec<Rejected> = stmt
        .query_map([&run.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, kind, job_id, summary, tool_name, input, reason, at) in rejected {
        let Some(job) = jobs.iter().find(|j| Some(&j.id) == job_id.as_ref()) else { continue };
        let reason = reason.as_deref().map(str::trim).filter(|r| !r.is_empty()).unwrap_or("Rejected without a reason");
        if kind == "tool" {
            // A tool call the agent wanted and someone refused
            let Some(agent) = agent_of_job(wf, job) else { continue };
            let context = format!("{}: {}", tool_name.as_deref().unwrap_or("A tool"), cut(input.as_deref().unwrap_or_default(), CONTEXT_MAX));
            found.push((agent, signal(format!("tool:{id}"), "toolDenied", at, Some(step_label(job)), reason, Some(context))));
        } else if job.kind != "team" {
            // A gate someone rejected, for the step it sent the run back to. A team's stop rule is no judgement of its work
            let Some(target) = wf.find(&job.step_id).and_then(|gate| gate.step.on_reject.clone()) else { continue };
            let Some(agent) = wf.find(&target).and_then(|redo| agent_of_step(redo.step)) else { continue };
            let step = Some(label(&target, &job.scope));
            found.push((agent, signal(format!("gate:{id}"), "rejection", at, step, reason, Some(cut(&summary, CONTEXT_MAX)))));
        }
    }

    // What people wrote on the board themselves. A rejection's reason is posted there too, under the gate's job
    let mut stmt = conn.prepare("SELECT id, at, addressee, body FROM notes WHERE run_id = ?1 AND agent IS NULL AND job_id IS NULL")?;
    let notes: Vec<(i64, String, Option<String>, String)> =
        stmt.query_map([&run.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<_>>()?;
    for (id, at, to, body) in notes {
        let mut readers: Vec<(String, Option<String>)> = Vec::new();
        match to.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            // For an agent type, or for a step
            Some(to) => {
                if let Some(agent) = wf.agents.iter().find(|a| a.id.eq_ignore_ascii_case(to)) {
                    readers.push((agent.id.clone(), None));
                } else if let Some(agent) = wf.find(to).and_then(|p| agent_of_step(p.step)) {
                    readers.push((agent, Some(to.to_string())));
                }
            }
            // For everyone: the agents at work when it was posted
            None => {
                for job in jobs.iter().filter(|j| works(j)) {
                    let started = job.started_at.as_deref().is_some_and(|s| s <= at.as_str());
                    let ended = job.ended_at.as_deref().is_some_and(|e| e < at.as_str());
                    if started && !ended {
                        if let Some(agent) = agent_of_job(wf, job) {
                            readers.push((agent, Some(step_label(job))));
                        }
                    }
                }
            }
        }
        for (agent, step) in readers {
            found.push((agent, signal(format!("note:{id}"), "note", at.clone(), step, &body, None)));
        }
    }
    Ok(found)
}

// ---- Counts before and after a change ----

/// What went wrong for one agent type in a set of runs, by the same rules as its signals.
#[derive(Serialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub runs: usize,
    /// Gates rejected, for a step of this agent type
    pub rejected: usize,
    /// Reviews that found blocking problems in its work
    pub blocking: usize,
    /// Its jobs that failed
    pub failed: usize,
}

/// The counts of the runs after a change to an agent type's instructions, and of as many runs just before it.
#[derive(Serialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BeforeAfter {
    /// The runs after the change, 20 at most, whether or not as many came before it
    pub since: usize,
    pub before: Counts,
    pub after: Counts,
}

/// Compares the runs an agent type made with its instructions `old`, before `at`, with those it made with `new`,
/// from `at` until `until` (when the change was restored): the 20 first runs after it and as many runs just
/// before it. Only the runs that had those very instructions count, so an edit by hand in between is no part
/// of either.
pub fn before_after(conn: &Connection, agent: &str, old: &str, new: &str, at: &str, until: Option<&str>) -> Result<BeforeAfter> {
    let after = runs_with(conn, agent, new, Some(at), until, false, RUNS_MAX)?;
    let before = runs_with(conn, agent, old, None, Some(at), true, after.len())?;
    let n = before.len().min(after.len());
    Ok(BeforeAfter { since: after.len(), before: count(conn, agent, &before[..n])?, after: count(conn, agent, &after[..n])? })
}

/// Up to `max` runs started from `from` and before `to`, oldest or newest first, whose shared agent type `agent`
/// had the instructions `instructions`.
fn runs_with(
    conn: &Connection,
    agent: &str,
    instructions: &str,
    from: Option<&str>,
    to: Option<&str>,
    newest_first: bool,
    max: usize,
) -> Result<Vec<(RunInfo, Workflow)>> {
    let mut found = Vec::new();
    if max == 0 {
        return Ok(found);
    }
    // The agent type's id in quotes is in the workflow of every run that used it: the others aren't read
    let named = format!("%\"{}\"%", agent.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    let order = if newest_first { "DESC" } else { "ASC" };
    let mut stmt = conn.prepare(&format!(
        "SELECT id, number, workflow_name, workflow_json, ticket_key, folder FROM runs
         WHERE workflow_json LIKE ?1 ESCAPE '\\' AND (?2 IS NULL OR started_at >= ?2) AND (?3 IS NULL OR started_at < ?3)
         ORDER BY started_at {order}, rowid {order}"
    ))?;
    let mut rows = stmt.query(params![named, from, to])?;
    while let Some(r) = rows.next()? {
        let json: String = r.get(3)?;
        let Ok(wf) = serde_json::from_str::<Workflow>(&json) else { continue };
        let had = wf.agents.iter().find(|a| a.shared && a.id == agent).map(|a| a.instructions.as_deref().unwrap_or_default().trim());
        if had == Some(instructions.trim()) {
            found.push((RunInfo { id: r.get(0)?, number: r.get(1)?, workflow_name: r.get(2)?, ticket_key: r.get(4)?, folder: r.get(5)? }, wf));
            if found.len() == max {
                break;
            }
        }
    }
    Ok(found)
}

fn count(conn: &Connection, agent: &str, runs: &[(RunInfo, Workflow)]) -> Result<Counts> {
    let mut counts = Counts { runs: runs.len(), ..Counts::default() };
    for (run, wf) in runs {
        // One review job may put its findings down to the agent type once per step it read
        let mut seen: Vec<String> = Vec::new();
        for (to, signal) in of_run(conn, run, wf)? {
            if to != agent || seen.contains(&signal.id) {
                continue;
            }
            match signal.kind {
                "rejection" => counts.rejected += 1,
                "findings" => counts.blocking += 1,
                "failure" => counts.failed += 1,
                _ => {}
            }
            seen.push(signal.id);
        }
    }
    Ok(counts)
}

fn jobs(conn: &Connection, run_id: &str) -> Result<Vec<JobRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, step_id, scope, kind, state, attempt, output, error, data, started_at, ended_at FROM jobs WHERE run_id = ?1 ORDER BY rowid",
    )?;
    let rows = stmt
        .query_map(params![run_id], |r| {
            Ok(JobRow {
                id: r.get(0)?,
                step_id: r.get(1)?,
                scope: r.get(2)?,
                kind: r.get(3)?,
                state: r.get(4)?,
                attempt: r.get(5)?,
                output: r.get(6)?,
                error: r.get(7)?,
                data: r.get::<_, Option<String>>(8)?.and_then(|d| serde_json::from_str(&d).ok()),
                started_at: r.get(9)?,
                ended_at: r.get(10)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// An agent session doing a step's work: the step's own, a team member's, or a colleague asked a question.
/// A chat with a person after the step, an action and a gate are none.
fn works(job: &JobRow) -> bool {
    matches!(job.kind.as_str(), "agent" | "member" | "ask")
}

/// The agent type of a job: after the `~` for a team member or a colleague (`design~architect`), the step's otherwise.
fn agent_of_job(wf: &Workflow, job: &JobRow) -> Option<String> {
    match job.step_id.split_once('~') {
        Some((_, agent)) => Some(agent.to_string()),
        None => wf.find(&job.step_id).and_then(|p| p.step.agent.clone()),
    }
}

/// The agent type a step's result is put down to: its own, or its team's lead.
fn agent_of_step(step: &Step) -> Option<String> {
    match &step.team {
        Some(team) => Some(team.lead.clone()),
        None => step.agent.clone(),
    }
}

/// The step a job belongs to as Runs labels it, without the `~agent` of a member or a colleague.
fn step_label(job: &JobRow) -> String {
    label(job.step_id.split('~').next().unwrap_or(&job.step_id), &job.scope)
}

/// The steps an input reads: `steps.build.output` and `{{ steps.fix.output }}` give `build` and `fix`.
fn steps_read(input: &str) -> Vec<String> {
    const PREFIX: &str = "steps.";
    let mut ids: Vec<String> = Vec::new();
    for (at, _) in input.match_indices(PREFIX) {
        // `missteps.x` and `my.steps.x` name no step
        let own_word = input[..at].chars().next_back().is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '.'));
        let id: String = input[at + PREFIX.len()..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
        if own_word && !id.is_empty() && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// The start of a text, cut at a character, with `…` when something was left out.
fn cut(text: &str, max: usize) -> String {
    let text = text.trim();
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_steps_an_input_names() {
        assert_eq!(steps_read("steps.build.output"), ["build"]);
        assert_eq!(steps_read("Build: {{ steps.build.output }}\n\nFixes: {{ steps.fix-it.output }} {{ steps.build.output.url }}"), ["build", "fix-it"]);
        assert!(steps_read("the missteps.x and nothing else").is_empty());
        assert!(steps_read("").is_empty());
    }

    #[test]
    fn cuts_long_texts_at_a_character() {
        assert_eq!(cut("  short  ", 10), "short");
        assert_eq!(cut("één twee drie", 8), "één twee…");
    }

    /// What a real database gives, in counts and step names only: run it on a copy, never on the file the app has open.
    /// The copy is brought to this build's schema first, as the app would at its next start.
    /// `SPROCKET_SIGNALS_DB=<copy> cargo test --lib signals_of_a_real_database -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn signals_of_a_real_database() {
        let Some(path) = std::env::var_os("SPROCKET_SIGNALS_DB") else { return };
        let db = crate::db::Db::open(std::path::Path::new(&path)).unwrap();
        let conn = db.0.lock().unwrap();
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        println!("schema version {version}");
        let (mut runs, mut unread, mut unshared) = (0, 0, 0);
        let mut stmt = conn.prepare("SELECT workflow_json FROM runs").unwrap();
        for json in stmt.query_map([], |r| r.get::<_, String>(0)).unwrap() {
            runs += 1;
            match serde_json::from_str::<Workflow>(&json.unwrap()) {
                Err(_) => unread += 1,
                Ok(wf) if !wf.agents.iter().any(|a| a.shared) => unshared += 1,
                Ok(_) => {}
            }
        }
        println!("{runs} runs: {unread} whose workflow can't be read, {unshared} with no shared agent type");
        for (agent, signals) in all(&conn).unwrap() {
            println!("{agent}: {}", signals.len());
            for s in signals {
                println!("  {} at {} in run {} ({}), context: {}", s.kind, s.step.as_deref().unwrap_or("-"), s.run_number, s.workflow_name, s.context.is_some());
            }
        }
    }
}
