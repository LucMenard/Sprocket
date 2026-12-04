//! Talking with a step's agent. While the step works, a message goes into its session and the agent reads it at
//! its next turn. Once the step has ended, a message resumes its session as a `chat` job of its own: the run
//! doesn't wait for it and doesn't move because of it, and the step keeps its output.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;

use super::steps::{activity, agent_spec, is_active, job, load_run, new_id, Job, Out};
use crate::db::NOW;
use crate::error::{AppError, Result};
use crate::host::protocol::CoreMessage;

/// The longest message a person can send an agent.
pub const MAX_MESSAGE: usize = 20_000;

/// Jobs that run an agent session someone can talk to while it works.
fn live_kind(kind: &str) -> bool {
    matches!(kind, "agent" | "action" | "member" | "ask" | "chat")
}

fn short(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    let cut: String = line.chars().take(80).collect();
    if cut.len() < text.len() { format!("{cut}…") } else { cut }
}

/// A person's message to the agent of a job: into its session while it works, a chat on its session once it's over.
/// `by` is who wrote it, when the message came from an app; the activity log says so.
pub fn say(conn: &Connection, job_id: &str, text: &str, by: Option<&str>, out: &mut Out) -> Result<()> {
    let text = text.trim();
    if text.is_empty() {
        return Err(AppError::new("invalid", "Write something to send"));
    }
    if text.chars().count() > MAX_MESSAGE {
        return Err(AppError::new("invalid", format!("A message can be {MAX_MESSAGE} characters at most")));
    }
    let j = job(conn, job_id)?.ok_or_else(|| AppError::new("notFound", "No such job"))?;
    if !live_kind(&j.kind) {
        return Err(AppError::new("invalid", "Only a step that runs an agent can be talked to"));
    }
    if !out.ready {
        return Err(AppError::new("conflict", "The agent host isn't running: try again in a moment"));
    }
    // A chat goes on the step's job, not on an earlier chat
    let root = if j.kind == "chat" { parent(conn, &j)? } else { j };
    if is_active(&root.state) {
        return send(conn, &root, text, by, out);
    }
    if let Some(chat) = active_chat(conn, &root.id)? {
        return send(conn, &chat, text, by, out);
    }
    start_chat(conn, &root, text, by, out)
}

/// The host got a message for a job that had ended meanwhile: it becomes a chat.
pub fn on_missed(conn: &Connection, job_id: &str, text: &str, out: &mut Out) -> Result<()> {
    let Some(j) = job(conn, job_id)? else { return Ok(()) };
    let root = if j.kind == "chat" { parent(conn, &j)? } else { j };
    let started = match active_chat(conn, &root.id)? {
        Some(chat) => send(conn, &chat, text, None, out),
        None => start_chat(conn, &root, text, None, out),
    };
    if let Err(e) = started {
        activity(conn, &root.run_id, Some(&root.id), "talk.failed", &e.message)?;
    }
    Ok(())
}

fn parent(conn: &Connection, chat: &Job) -> Result<Job> {
    let id: Option<String> = conn.query_row("SELECT parent_job FROM jobs WHERE id = ?1", [&chat.id], |r| r.get(0))?;
    id.and_then(|id| job(conn, &id).transpose())
        .transpose()?
        .ok_or_else(|| AppError::new("notFound", "The step of this chat is gone"))
}

fn active_chat(conn: &Connection, root: &str) -> Result<Option<Job>> {
    let id: Option<String> = conn
        .query_row(
            "SELECT id FROM jobs WHERE parent_job = ?1 AND kind = 'chat' AND state IN ('running', 'waiting') ORDER BY rowid DESC LIMIT 1",
            [root],
            |r| r.get(0),
        )
        .optional()?;
    id.map(|id| job(conn, &id)).transpose().map(Option::flatten)
}

/// What the activity log says of a message: the start of it, and who wrote it when that is known.
fn logged(text: &str, by: Option<&str>) -> String {
    match by {
        Some(by) => format!("{by}: {}", short(text)),
        None => short(text),
    }
}

fn send(conn: &Connection, j: &Job, text: &str, by: Option<&str>, out: &mut Out) -> Result<()> {
    out.messages.push(CoreMessage::JobSay { job_id: j.id.clone(), text: text.to_string() });
    activity(conn, &j.run_id, Some(&j.id), "talk.said", &logged(text, by))
}

/// Resumes the step's session (as its latest chat left it) with the person's message, as a chat job.
fn start_chat(conn: &Connection, root: &Job, text: &str, by: Option<&str>, out: &mut Out) -> Result<()> {
    if !matches!(root.kind.as_str(), "agent" | "action") {
        return Err(AppError::new("conflict", "This agent's session is over: only a step's own agent can be talked to afterwards"));
    }
    let session: Option<String> = conn
        .query_row(
            "SELECT sdk_session_id FROM jobs WHERE (id = ?1 OR (parent_job = ?1 AND kind = 'chat')) AND sdk_session_id IS NOT NULL
             ORDER BY rowid DESC LIMIT 1",
            [&root.id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(session) = session else {
        return Err(AppError::new("conflict", "This step's agent never started: there is no session to talk to"));
    };
    let run = load_run(conn, &root.run_id)?;
    let place = run.wf.find(&root.step_id).ok_or_else(|| AppError::new("notFound", "The workflow of this run has no such step"))?;
    let agent = agent_spec(&run, place.step.agent.as_deref().unwrap_or_default())?;
    let step_id = format!("{}~you", root.step_id);
    let attempt: i64 =
        conn.query_row("SELECT count(*) + 1 FROM jobs WHERE parent_job = ?1 AND kind = 'chat'", [&root.id], |r| r.get(0))?;
    let id = new_id();
    conn.execute(
        &format!(
            "INSERT INTO jobs (id, run_id, step_id, scope, kind, state, attempt, started_at, parent_job, question)
             VALUES (?1, ?2, ?3, ?4, 'chat', 'running', ?5, {NOW}, ?6, ?7)"
        ),
        params![id, run.id, step_id, root.scope, attempt, root.id, text],
    )?;
    // The session doesn't repeat its prompt: the transcript shows what the person wrote
    let shown = json!({ "type": "user", "sprocket": "you", "message": { "role": "user", "content": text } });
    conn.execute(
        &format!("INSERT INTO messages (job_id, seq, body, at) VALUES (?1, 1, ?2, {NOW})"),
        params![id, shown.to_string()],
    )?;
    activity(conn, &run.id, Some(&root.id), "talk.said", &logged(text, by))?;
    let prompt = format!(
        "Your step is over and the workflow has moved on without waiting. The person running it now writes to you \
         about it. Answer them; change files only if they ask you to.\n\n{text}"
    );
    out.messages.push(CoreMessage::JobResume { job_id: id, cwd: run.folder, sdk_session_id: session, prompt, agent, output_schema: None });
    Ok(())
}
