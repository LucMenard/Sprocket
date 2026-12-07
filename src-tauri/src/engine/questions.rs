//! Questions: a quick read-only exchange with an agent about some code, outside any run (LeafDiff's "Explain").
//! No steps, no approvals, no board: one agent session in a folder, with follow-ups that continue it. A question about
//! a run's job can start from that job's own session, forked, so the agent knows why it did what it did.
//!
//! The agent host knows each turn of a question as a job of its own, `<question id>~<turn>`: its messages come back as
//! job messages, and `on_host` takes the ones that belong to a question before the run engine sees them. A turn's own
//! id keeps a stopped turn's late messages out of the next one.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::AskPolicy;
use crate::db::NOW;
use crate::error::{AppError, Result};
use crate::host::protocol::{AgentSpec, BoardAccess, CoreMessage, HostMessage, Limits};

use super::steps::{self, Out};
use super::{PullRequestRef, TicketRef};

pub const MAX_QUESTION: usize = 4000;
pub const MAX_CONTEXT: usize = 20_000;
/// Questions answered at once: each is an agent session
const MAX_RUNNING: i64 = 4;
/// A question is quick: it stops well before a step would
const LIMITS: Limits = Limits { max_turns: Some(30), budget_usd: Some(2.0), minutes: Some(10) };
/// What a question's agent may use, whatever its agent type allows: reading only
const READ_TOOLS: [&str; 3] = ["Read", "Grep", "Glob"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewQuestion {
    /// A shared agent type: its model and instructions (its tools and policy don't apply)
    pub agent_type: String,
    /// The folder to read; for `fromJob`, the job's run's folder is used instead
    #[serde(default)]
    pub folder: Option<String>,
    /// What it is about: a finding, a comment, a diff hunk, a file
    #[serde(default)]
    pub context: String,
    pub question: String,
    #[serde(default)]
    pub pull_request: Option<PullRequestRef>,
    #[serde(default)]
    pub ticket: Option<TicketRef>,
    /// A run's agent job: the question continues a fork of its session
    #[serde(default)]
    pub from_job: Option<String>,
    #[serde(default)]
    pub asked_by: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub question: String,
    /// Grows while the agent works; its final answer when the turn is done
    pub answer: Option<String>,
    pub at: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuestionView {
    pub id: String,
    pub agent_type: String,
    /// `running`, `done` (its last turn is answered), `failed`, `stopped` or `interrupted`
    pub state: String,
    pub turns: Vec<Turn>,
    pub cost_usd: f64,
    pub error: Option<String>,
    pub folder: String,
    pub pull_request: Option<PullRequestRef>,
    pub ticket_key: Option<String>,
    pub from_job: Option<String>,
    pub asked_by: String,
    pub created_at: String,
}

fn invalid(why: impl Into<String>) -> AppError {
    AppError::new("invalid", why)
}

fn text_of(text: &str, what: &str, most: usize) -> Result<String> {
    let text = text.trim();
    if text.chars().count() > most {
        return Err(invalid(format!("The {what} is at most {most} characters")));
    }
    Ok(text.to_string())
}

/// Questions answered at once count only while they may still be at work: a session lost without its end doesn't
/// hold a place for ever
fn running(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT count(*) FROM questions q WHERE q.state = 'running'
         AND (SELECT max(t.at) FROM question_turns t WHERE t.question_id = q.id) > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-15 minutes')",
        [],
        |r| r.get(0),
    )?)
}

fn room(conn: &Connection) -> Result<()> {
    let n = running(conn)?;
    if n >= MAX_RUNNING {
        return Err(AppError::new("busy", format!("{n} questions are being answered, the most at once: try again in a moment")));
    }
    Ok(())
}

/// The host's id for a question's turn
fn turn_job(id: &str, seq: i64) -> String {
    format!("{id}~{seq}")
}

/// The agent for a question: its type's model and instructions, reading tools only and only in its folder, no MCP
/// server, no board, the user's settings only (never the folder's hooks or MCP servers).
fn spec(agent: &crate::agent::AgentType) -> AgentSpec {
    AgentSpec {
        model: agent.model.clone(),
        ask: AskPolicy::Never,
        tools: READ_TOOLS.iter().map(|t| t.to_string()).collect(),
        mcp: Vec::new(),
        instructions: agent.instructions.clone(),
        board: BoardAccess::Off,
        colleagues: Vec::new(),
        limits: Some(LIMITS),
        read_only: true,
        team: None,
        allow_bash: Vec::new(),
        user_settings_only: true,
        findings: false,
        folder_only: true,
    }
}

fn prompt(heading: &str, context: &str, question: &str, from_job: bool) -> String {
    let role = if from_job {
        "A person following your work asks you a question on the side. Answer it; don't go on with your step, don't \
         report findings and don't change any file."
    } else {
        "A person asks you a question about the code in this folder. Answer it from the code; you can read files, never \
         change them."
    };
    let mut p = format!("{heading}\n\n{role} Be direct and short: what it is, why it matters here, how it could be fixed.\n");
    if !context.is_empty() {
        p.push_str(&format!("\n## What the question is about\n\n{context}\n"));
    }
    p.push_str(&format!("\n## The question\n\n{question}\n"));
    p
}

/// Starts a question: an agent session in the folder, or a fork of a run job's session.
pub fn ask(conn: &Connection, agents: &crate::agent::AgentList, q: NewQuestion, out: &mut Out) -> Result<String> {
    let question = text_of(&q.question, "question", MAX_QUESTION)?;
    let question = if question.is_empty() { "Explain what this is about, why it matters here, and how it could be fixed.".to_string() } else { question };
    let context = text_of(&q.context, "context", MAX_CONTEXT)?;
    let by_id = agents.by_id();
    let agent = by_id.get(&q.agent_type).ok_or_else(|| AppError::new("notFound", format!("No agent type `{}`", q.agent_type)))?;
    if !out.ready {
        return Err(AppError::new("conflict", "The agent host isn't ready"));
    }
    room(conn)?;

    // What it is about: a run's job (its folder, its subject, its session), or what the caller says
    let (folder, pull_request, ticket_key, fork_of) = match q.from_job.as_deref() {
        Some(job_id) => {
            let job = steps::job(conn, job_id)?.ok_or_else(|| AppError::new("notFound", "No such job"))?;
            if job.kind != "agent" {
                return Err(invalid("Only an agent step's job can be asked about its work"));
            }
            let session = job.session.clone().ok_or_else(|| AppError::new("conflict", "That job's agent never started: no session to ask"))?;
            let run = steps::load_run(conn, &job.run_id)?;
            let ticket = run.has_ticket().then(|| run.ticket_key.clone());
            (run.folder.clone(), run.pull_request.clone(), ticket, Some((session, run)))
        }
        None => {
            if q.ticket.is_some() && q.pull_request.is_some() {
                return Err(invalid("A question is about a ticket or a pull request, not both"));
            }
            if let Some(pr) = &q.pull_request {
                pr.check().map_err(invalid)?;
            }
            if let Some(t) = &q.ticket {
                if !super::valid_issue_key(&t.key) {
                    return Err(invalid("The ticket key must look like ABC-123"));
                }
            }
            let folder = super::worktree_folder(q.folder.as_deref().unwrap_or_default())?;
            (folder, q.pull_request.clone(), q.ticket.as_ref().map(|t| t.key.clone()), None)
        }
    };
    let heading = match (&fork_of, &pull_request, &q.ticket) {
        (Some((_, run)), _, _) => run.heading(),
        (None, Some(pr), _) => pr.heading(),
        (None, None, Some(t)) => format!("Jira ticket {}: {}\n{}", t.key, t.title, t.url),
        (None, None, None) => format!("The repository at {folder}."),
    };

    let id = steps::new_id();
    let asked_by = q.asked_by.as_deref().map(str::trim).filter(|b| !b.is_empty()).unwrap_or("Someone").to_string();
    conn.execute(
        &format!(
            "INSERT INTO questions (id, agent_type, folder, context, pr_key, pull_request, ticket_key, from_job, asked_by, state, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'running', {NOW})"
        ),
        params![
            id,
            q.agent_type,
            folder,
            context,
            pull_request.as_ref().map(|p| p.key()),
            pull_request.as_ref().map(|p| serde_json::to_string(p).expect("serializable")),
            ticket_key,
            q.from_job,
            asked_by,
        ],
    )?;
    let seq = add_turn(conn, &id, &question)?;
    log(conn, &id, fork_of.as_ref().map(|(_, run)| run.id.as_str()), "question.asked", &format!("{} asks {}", asked_by, q.agent_type))?;
    let agent = spec(agent);
    let prompt = prompt(&heading, &context, &question, fork_of.is_some());
    let job_id = turn_job(&id, seq);
    out.messages.push(match fork_of {
        Some((sdk_session_id, _)) => CoreMessage::JobFork { job_id, cwd: folder, sdk_session_id, prompt, agent },
        None => CoreMessage::JobStart { job_id, cwd: folder, prompt, agent, output_schema: None },
    });
    Ok(id)
}

/// Another question in the same session, once the last one is answered (or stopped).
pub fn follow_up(conn: &Connection, agents: &crate::agent::AgentList, id: &str, text: &str, out: &mut Out) -> Result<()> {
    let question = text_of(text, "question", MAX_QUESTION)?;
    if question.is_empty() {
        return Err(invalid("The question is empty"));
    }
    struct Asked {
        state: String,
        agent_type: String,
        folder: String,
        session: Option<String>,
    }
    let Asked { state, agent_type, folder, session } = conn
        .query_row("SELECT state, agent_type, folder, sdk_session_id FROM questions WHERE id = ?1", [id], |r| {
            Ok(Asked { state: r.get(0)?, agent_type: r.get(1)?, folder: r.get(2)?, session: r.get(3)? })
        })
        .optional()?
        .ok_or_else(|| AppError::new("notFound", "No such question"))?;
    if state == "running" {
        return Err(AppError::new("conflict", "The agent is still answering: wait for it, or stop it"));
    }
    let session = session.ok_or_else(|| AppError::new("conflict", "The agent never started: ask again"))?;
    let by_id = agents.by_id();
    let agent = by_id.get(&agent_type).ok_or_else(|| AppError::new("notFound", format!("No agent type `{agent_type}` any more")))?;
    if !out.ready {
        return Err(AppError::new("conflict", "The agent host isn't ready"));
    }
    room(conn)?;
    conn.execute("UPDATE questions SET state = 'running', error = NULL, ended_at = NULL WHERE id = ?1", [id])?;
    let seq = add_turn(conn, id, &question)?;
    log(conn, id, None, "question.followed_up", &agent_type)?;
    let job_id = turn_job(id, seq);
    out.messages.push(CoreMessage::JobResume { job_id, cwd: folder, sdk_session_id: session, prompt: question, agent: spec(agent), output_schema: None });
    Ok(())
}

pub fn cancel(conn: &Connection, id: &str, out: &mut Out) -> Result<()> {
    let state: Option<String> = conn.query_row("SELECT state FROM questions WHERE id = ?1", [id], |r| r.get(0)).optional()?;
    match state.as_deref() {
        None => Err(AppError::new("notFound", "No such question")),
        Some("running") => {
            conn.execute(&format!("UPDATE questions SET state = 'stopped', ended_at = {NOW} WHERE id = ?1"), [id])?;
            log(conn, id, None, "question.stopped", "")?;
            out.messages.push(CoreMessage::JobStop { job_id: turn_job(id, last_turn(conn, id)?) });
            Ok(())
        }
        Some(_) => Ok(()),
    }
}

fn last_turn(conn: &Connection, id: &str) -> Result<i64> {
    Ok(conn.query_row("SELECT coalesce(max(seq), 0) FROM question_turns WHERE question_id = ?1", [id], |r| r.get(0))?)
}

/// A new turn's question; its number
fn add_turn(conn: &Connection, id: &str, question: &str) -> Result<i64> {
    let seq = last_turn(conn, id)? + 1;
    conn.execute(&format!("INSERT INTO question_turns (question_id, seq, question, at) VALUES (?1, ?2, ?3, {NOW})"), params![id, seq, question])?;
    Ok(seq)
}

fn log(conn: &Connection, id: &str, run_id: Option<&str>, what: &str, detail: &str) -> Result<()> {
    conn.execute("INSERT INTO activity (run_id, what, detail) VALUES (?1, ?2, ?3)", params![run_id, what, format!("{detail} ({id})")])?;
    Ok(())
}

fn set_answer(conn: &Connection, id: &str, answer: &str) -> Result<()> {
    conn.execute(
        "UPDATE question_turns SET answer = ?2 WHERE question_id = ?1 AND seq = (SELECT max(seq) FROM question_turns WHERE question_id = ?1)",
        params![id, answer],
    )?;
    Ok(())
}

/// The text an assistant message says, if any: what the answer is so far.
fn said(message: &Value) -> Option<String> {
    if message.get("type")?.as_str()? != "assistant" {
        return None;
    }
    let text: Vec<&str> = message
        .pointer("/message/content")?
        .as_array()?
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect();
    (!text.is_empty()).then(|| text.join("\n"))
}

/// What the host says about a question's session. False when `message` isn't about a question: the run engine takes it.
pub fn on_host(conn: &Connection, message: &HostMessage, out: &mut Out) -> Result<bool> {
    let job_id = match message {
        HostMessage::JobStarted { job_id, .. }
        | HostMessage::JobMessage { job_id, .. }
        | HostMessage::JobEnded { job_id, .. }
        | HostMessage::ToolAsk { job_id, .. } => job_id,
        _ => return Ok(false),
    };
    let Some((id, seq)) = job_id.split_once('~').and_then(|(id, seq)| Some((id, seq.parse::<i64>().ok()?))) else { return Ok(false) };
    let row: Option<(String, Option<String>)> =
        conn.query_row("SELECT state, from_job FROM questions WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((state, from_job)) = row else { return Ok(false) };
    // A turn before the last one (stopped, then followed up): only what it cost still counts
    let current = seq == last_turn(conn, id)?;
    match message {
        HostMessage::JobStarted { sdk_session_id, .. } if current => {
            // A fork must have a session of its own: never go on in the job's
            let source: Option<String> = match &from_job {
                Some(job) if seq == 1 => conn.query_row("SELECT sdk_session_id FROM jobs WHERE id = ?1", [job], |r| r.get(0)).optional()?.flatten(),
                _ => None,
            };
            if source.as_deref() == Some(sdk_session_id.as_str()) {
                let why = "The agent went on in the job's own session instead of a copy: stopped";
                conn.execute(&format!("UPDATE questions SET state = 'failed', error = ?2, ended_at = {NOW} WHERE id = ?1"), params![id, why])?;
                out.messages.push(CoreMessage::JobStop { job_id: job_id.clone() });
                return Ok(true);
            }
            // A follow-up resumes the same session; a fork gets a session of its own
            conn.execute("UPDATE questions SET sdk_session_id = ?2 WHERE id = ?1", params![id, sdk_session_id])?;
        }
        HostMessage::JobMessage { message, .. } if current && state == "running" => {
            if let Some(text) = said(message) {
                set_answer(conn, id, &text)?;
            }
        }
        HostMessage::ToolAsk { ask_id, .. } => {
            // Nothing a question's agent can use needs asking: whatever asks is refused
            out.messages.push(CoreMessage::ToolAnswer {
                ask_id: ask_id.clone(),
                behavior: crate::host::protocol::Behavior::Deny,
                message: Some("A question only reads: answer from what you can read".into()),
            });
        }
        HostMessage::JobEnded { result, output, cost_usd, error, .. } => {
            conn.execute("UPDATE questions SET cost_usd = coalesce(cost_usd, 0) + coalesce(?2, 0) WHERE id = ?1", params![id, cost_usd])?;
            if !current || state != "running" {
                return Ok(true);
            }
            if result == "success" {
                if let Some(answer) = output.as_deref().filter(|a| !a.trim().is_empty()) {
                    set_answer(conn, id, answer)?;
                }
                conn.execute(&format!("UPDATE questions SET state = 'done', ended_at = {NOW} WHERE id = ?1"), [id])?;
            } else {
                let why = error.clone().unwrap_or_else(|| result.clone());
                conn.execute(&format!("UPDATE questions SET state = 'failed', error = ?2, ended_at = {NOW} WHERE id = ?1"), params![id, why])?;
            }
        }
        _ => {}
    }
    Ok(true)
}

/// The agent host stopped, or Sprocket starts again: questions being answered are interrupted (a follow-up resumes).
pub fn interrupt_all(conn: &Connection, why: &str) -> Result<()> {
    conn.execute(&format!("UPDATE questions SET state = 'interrupted', error = ?1, ended_at = {NOW} WHERE state = 'running'"), [why])?;
    Ok(())
}

pub fn view(conn: &Connection, id: &str) -> Result<QuestionView> {
    let mut q = conn
        .query_row(
            "SELECT id, agent_type, state, coalesce(cost_usd, 0), error, folder, pull_request, ticket_key, from_job, asked_by, created_at
             FROM questions WHERE id = ?1",
            [id],
            |r| {
                Ok(QuestionView {
                    id: r.get(0)?,
                    agent_type: r.get(1)?,
                    state: r.get(2)?,
                    turns: Vec::new(),
                    cost_usd: r.get(3)?,
                    error: r.get(4)?,
                    folder: r.get(5)?,
                    pull_request: r.get::<_, Option<String>>(6)?.and_then(|j| serde_json::from_str(&j).ok()),
                    ticket_key: r.get(7)?,
                    from_job: r.get(8)?,
                    asked_by: r.get(9)?,
                    created_at: r.get(10)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| AppError::new("notFound", "No such question"))?;
    let mut stmt = conn.prepare("SELECT question, answer, at FROM question_turns WHERE question_id = ?1 ORDER BY seq")?;
    q.turns = stmt
        .query_map([id], |r| Ok(Turn { question: r.get(0)?, answer: r.get(1)?, at: r.get(2)? }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(q)
}
