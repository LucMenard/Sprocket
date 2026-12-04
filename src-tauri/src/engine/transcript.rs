//! A step's conversation with its agent, as an app reads it. The stored messages are the Agent SDK's own JSON; this
//! keeps what a person follows (what the agent said, one line per tool it used, what the person wrote) and numbers
//! it. The chats of an ended step are joined to it in order, so there is one conversation per agent.

use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;

use crate::error::{AppError, Result};

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Line {
    /// Counts from 1 over the whole conversation and only grows: an app asks for what came after the last one it has
    pub seq: i64,
    pub at: Option<String>,
    /// `agent`, `tool` (one line, such as `Bash · git diff`) or `you`
    pub role: &'static str,
    pub text: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    /// The step's own job, also when the job asked for was one of its chats
    pub job_id: String,
    pub run_id: String,
    pub lines: Vec<Line>,
    /// `working`, `waiting` (for a decision on a tool ask: the agent reads nothing until it is made) or `idle`
    pub working: &'static str,
}

fn short(input: &Value) -> String {
    for key in ["command", "file_path", "pattern", "url", "query", "description"] {
        if let Some(text) = input.get(key).and_then(Value::as_str) {
            return one_line(text);
        }
    }
    one_line(&input.to_string())
}

fn one_line(text: &str) -> String {
    let first = text.lines().next().unwrap_or_default().trim();
    let cut: String = first.chars().take(160).collect();
    if cut.len() < first.len() || text.trim().lines().count() > 1 { format!("{cut}…") } else { cut }
}

fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks.iter().filter_map(|b| b.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join(" "),
        _ => String::new(),
    }
}

/// What one stored message shows, in order: `(role, text)`.
pub fn lines_of(message: &Value) -> Vec<(&'static str, String)> {
    let content = &message["message"]["content"];
    if message["sprocket"] == "you" {
        let text = text_of(content).trim().to_string();
        return if text.is_empty() { vec![] } else { vec![("you", text)] };
    }
    if message["type"] != "assistant" {
        return vec![];
    }
    let Some(blocks) = content.as_array() else { return vec![] };
    blocks
        .iter()
        .filter_map(|b| match b["type"].as_str()? {
            "text" => Some(("agent", b["text"].as_str()?.trim().to_string())).filter(|(_, t)| !t.is_empty()),
            "tool_use" => Some(("tool", format!("{} · {}", b["name"].as_str().unwrap_or("tool"), short(&b["input"])))),
            _ => None,
        })
        .collect()
}

/// Each agent working now, with its step's job id (a chat counts for its step), its run and how many messages
/// its conversation has: what the event stream compares to say that there is something new.
pub fn active_counts(conn: &Connection) -> Result<Vec<(String, String, i64)>> {
    let mut stmt = conn.prepare(
        "SELECT COALESCE(j.parent_job, j.id), j.run_id, count(m.seq) FROM jobs j LEFT JOIN messages m ON m.job_id = j.id
         WHERE j.kind IN ('agent', 'action', 'chat') AND j.state IN ('running', 'waiting')
         GROUP BY COALESCE(j.parent_job, j.id), j.run_id",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// The conversation of the step that `job_id` is, or belongs to as a chat; only the lines after `after`.
pub fn project(conn: &Connection, job_id: &str, after: i64) -> Result<Transcript> {
    let (root, run_id): (String, String) = conn
        .query_row("SELECT COALESCE(parent_job, id), run_id FROM jobs WHERE id = ?1", [job_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|_| AppError::new("notFound", "No such job"))?;

    // The step first, then its chats as they came
    let mut jobs = conn.prepare("SELECT id, state FROM jobs WHERE id = ?1 OR (parent_job = ?1 AND kind = 'chat') ORDER BY rowid")?;
    let jobs: Vec<(String, String)> = jobs.query_map([&root], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;

    let mut lines = Vec::new();
    let mut seq = 0;
    for (id, _) in &jobs {
        let mut stmt = conn.prepare("SELECT body, at FROM messages WHERE job_id = ?1 ORDER BY seq")?;
        let rows: Vec<(String, Option<String>)> = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        for (body, at) in rows {
            let Ok(message) = serde_json::from_str::<Value>(&body) else { continue };
            for (role, text) in lines_of(&message) {
                seq += 1;
                if seq > after {
                    lines.push(Line { seq, at: at.clone(), role, text });
                }
            }
        }
    }

    let active: Vec<&str> = jobs.iter().filter(|(_, s)| matches!(s.as_str(), "running" | "waiting")).map(|(id, _)| id.as_str()).collect();
    let mut asking = false;
    for id in &active {
        let n: i64 = conn.query_row("SELECT count(*) FROM approvals WHERE job_id = ?1 AND state = 'pending'", [id], |r| r.get(0))?;
        asking |= n > 0;
    }
    let working = if asking { "waiting" } else if active.is_empty() { "idle" } else { "working" };
    Ok(Transcript { job_id: root, run_id, lines, working })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn roles(message: Value) -> Vec<(&'static str, String)> {
        lines_of(&message)
    }

    #[test]
    fn what_the_agent_said_and_one_line_per_tool() {
        let m = json!({"type": "assistant", "message": {"content": [
            {"type": "text", "text": "  Looking at it.  "},
            {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "git diff HEAD~1"}},
            {"type": "tool_use", "id": "t2", "name": "Edit", "input": {"file_path": "src/a.rs", "old_string": "x"}},
            {"type": "text", "text": "   "}
        ]}});
        assert_eq!(
            roles(m),
            [("agent", "Looking at it.".to_string()), ("tool", "Bash · git diff HEAD~1".to_string()), ("tool", "Edit · src/a.rs".to_string())]
        );
    }

    #[test]
    fn a_long_or_multiline_command_is_cut_to_its_first_line() {
        let m = json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Bash", "input": {"command": "echo a\necho b"}}]}});
        assert_eq!(roles(m), [("tool", "Bash · echo a…".to_string())]);
        let long = "x".repeat(300);
        let m = json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Bash", "input": {"command": long}}]}});
        assert_eq!(roles(m)[0].1.chars().count(), "Bash · ".chars().count() + 161);
    }

    #[test]
    fn what_the_person_wrote_is_you_and_tool_results_and_metadata_are_left_out() {
        let you = json!({"type": "user", "sprocket": "you", "message": {"role": "user", "content": "Why that file?"}});
        assert_eq!(roles(you), [("you", "Why that file?".to_string())]);
        let result = json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "t1", "content": "ok"}]}});
        assert!(roles(result).is_empty());
        assert!(roles(json!({"type": "system", "subtype": "init"})).is_empty());
        assert!(roles(json!({"type": "result", "subtype": "success"})).is_empty());
    }
}
