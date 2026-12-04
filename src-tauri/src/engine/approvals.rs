//! Approvals seen from outside a run: every pending one in a single list (LeafDiff's Requests screen, the badge in
//! Tracket), and "always allow", a rule that answers the same tool ask by itself the next time.
//!
//! A rule is narrow on purpose. It belongs to one step of one workflow (that agent, in that workflow), to one tool,
//! and to one pattern: for `Bash` the command's first two words and `*` (the form `allowBash` uses, `git diff *`),
//! for any other tool exactly what was asked. It can be listed and removed.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

use crate::db::NOW;
use crate::error::{AppError, Result};

use super::views::ApprovalView;

/// A pending approval with what a list outside its run needs to place it.
#[derive(Serialize, Debug, Clone)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[serde(rename_all = "camelCase")]
pub struct PendingApproval {
    #[serde(flatten)]
    pub approval: ApprovalView,
    pub run_id: String,
    pub run_number: i64,
    pub workflow_id: String,
    pub workflow_name: String,
    /// The step the approval is for, as the workflow names it
    pub step_id: Option<String>,
    /// `ticket` key, or the pull request's key (`owner/name#412`); empty for a run on a folder
    pub ticket_key: String,
    pub pr_key: Option<String>,
    pub run_state: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RuleView {
    pub id: i64,
    pub workflow_id: String,
    pub step_id: String,
    pub tool_name: String,
    pub pattern: String,
    pub created_by: String,
    pub created_at: String,
}

/// Oldest first, so the one that has waited longest is on top.
pub fn pending(conn: &Connection) -> Result<Vec<PendingApproval>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.kind, a.job_id, a.summary, a.tool_name, a.input, a.created_at,
                r.id, r.number, r.workflow_id, r.workflow_json, j.step_id, r.ticket_key, r.pr_key, r.state
         FROM approvals a
         JOIN runs r ON r.id = a.run_id
         LEFT JOIN jobs j ON j.id = a.job_id
         WHERE a.state = 'pending'
         ORDER BY a.created_at, a.id",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let input: Option<String> = r.get(5)?;
            let workflow_json: String = r.get(10)?;
            Ok(PendingApproval {
                approval: ApprovalView {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    job_id: r.get(2)?,
                    summary: r.get(3)?,
                    tool_name: r.get(4)?,
                    input: input.and_then(|i| serde_json::from_str(&i).ok()),
                    created_at: r.get(6)?,
                },
                run_id: r.get(7)?,
                run_number: r.get(8)?,
                workflow_id: r.get(9)?,
                // The name the run started with, kept in its stored workflow
                workflow_name: serde_json::from_str::<Value>(&workflow_json)
                    .ok()
                    .and_then(|w| w.get("name").and_then(|n| n.as_str().map(String::from)))
                    .unwrap_or_default(),
                step_id: r.get(11)?,
                ticket_key: r.get(12)?,
                pr_key: r.get(13)?,
                run_state: r.get(14)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// How an approval ended: `pending`, `approved`, `rejected` or `expired`; None when there is no such approval.
pub fn state_of(conn: &Connection, id: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT state FROM approvals WHERE id = ?1", [id], |r| r.get(0)).optional()?)
}

/// Every run's state, for the event stream to tell what changed.
pub fn run_states(conn: &Connection) -> Result<Vec<crate::events::RunState>> {
    let mut stmt = conn.prepare("SELECT id, number, workflow_id, state, ticket_key, pr_key FROM runs")?;
    let rows = stmt
        .query_map([], |r| {
            Ok(crate::events::RunState { id: r.get(0)?, number: r.get(1)?, workflow_id: r.get(2)?, state: r.get(3)?, ticket_key: r.get(4)?, pr_key: r.get(5)? })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// What a rule would match for this ask, or None when the ask is too open to remember (a Bash command with no
/// words, an input that isn't an object).
pub fn pattern_for(tool_name: &str, input: &Value) -> Option<String> {
    if tool_name == "Bash" {
        let command = input.get("command")?.as_str()?;
        let words: Vec<&str> = command.split_whitespace().take(2).collect();
        if words.is_empty() || command.contains(['&', ';', '|', '`', '$', '>', '<', '\n']) {
            // A chained or redirected command would let the rest through: remember nothing
            return None;
        }
        return Some(format!("{} *", words.join(" ")));
    }
    input.as_object().filter(|o| !o.is_empty())?;
    Some(input.to_string())
}

fn glob_matches(pattern: &str, command: &str) -> bool {
    match pattern.strip_suffix(" *") {
        Some(prefix) => {
            let command = command.trim_start();
            command == prefix || command.strip_prefix(prefix).is_some_and(|rest| rest.starts_with(char::is_whitespace))
        }
        None => pattern == command,
    }
}

/// Whether a stored rule answers this ask.
pub fn allows(conn: &Connection, workflow_id: &str, step_id: &str, tool_name: &str, input: &Value) -> Result<bool> {
    let mut stmt = conn.prepare("SELECT pattern FROM approval_rules WHERE workflow_id = ?1 AND step_id = ?2 AND tool_name = ?3")?;
    let patterns: Vec<String> = stmt.query_map(params![workflow_id, step_id, tool_name], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(patterns.iter().any(|p| {
        if tool_name == "Bash" {
            let command = input.get("command").and_then(|c| c.as_str()).unwrap_or_default();
            // Never a chained command, whatever its first words say
            !command.contains(['&', ';', '|', '`', '$', '>', '<', '\n']) && glob_matches(p, command)
        } else {
            *p == input.to_string()
        }
    }))
}

/// Remembers the answer to a tool ask. Returns the rule, or None when the ask is too open to remember.
pub fn remember(conn: &Connection, approval_id: &str, by: &str) -> Result<Option<RuleView>> {
    let (workflow_id, step_id, tool_name, input, pr_key): (String, Option<String>, Option<String>, Option<String>, Option<String>) = conn
        .query_row(
            "SELECT r.workflow_id, j.step_id, a.tool_name, a.input, r.pr_key FROM approvals a
             JOIN runs r ON r.id = a.run_id LEFT JOIN jobs j ON j.id = a.job_id
             WHERE a.id = ?1 AND a.kind = 'tool'",
            [approval_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .map_err(|_| AppError::new("invalid", "Only a tool ask can be allowed always"))?;
    if pr_key.is_some() {
        // On a pull request nothing but reading runs without asking: nothing is remembered there
        return Ok(None);
    }
    let (Some(step_id), Some(tool_name)) = (step_id, tool_name) else { return Ok(None) };
    let input: Value = input.and_then(|i| serde_json::from_str(&i).ok()).unwrap_or(Value::Null);
    let Some(pattern) = pattern_for(&tool_name, &input) else { return Ok(None) };
    // The step's name with no `~you` suffix is the agent a person talks to: rules belong to the step itself
    let step_id = step_id.trim_end_matches("~you").to_string();
    if let Ok(existing) = conn.query_row(
        "SELECT id FROM approval_rules WHERE workflow_id = ?1 AND step_id = ?2 AND tool_name = ?3 AND pattern = ?4",
        params![workflow_id, step_id, tool_name, pattern],
        |r| r.get::<_, i64>(0),
    ) {
        return rule(conn, existing).map(Some);
    }
    conn.execute(
        &format!("INSERT INTO approval_rules (workflow_id, step_id, tool_name, pattern, created_by, created_at) VALUES (?1, ?2, ?3, ?4, ?5, {NOW})"),
        params![workflow_id, step_id, tool_name, pattern, by],
    )?;
    rule(conn, conn.last_insert_rowid()).map(Some)
}

fn rule(conn: &Connection, id: i64) -> Result<RuleView> {
    Ok(conn.query_row(
        "SELECT id, workflow_id, step_id, tool_name, pattern, created_by, created_at FROM approval_rules WHERE id = ?1",
        [id],
        row,
    )?)
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<RuleView> {
    Ok(RuleView {
        id: r.get(0)?,
        workflow_id: r.get(1)?,
        step_id: r.get(2)?,
        tool_name: r.get(3)?,
        pattern: r.get(4)?,
        created_by: r.get(5)?,
        created_at: r.get(6)?,
    })
}

pub fn rules(conn: &Connection) -> Result<Vec<RuleView>> {
    let mut stmt = conn.prepare("SELECT id, workflow_id, step_id, tool_name, pattern, created_by, created_at FROM approval_rules ORDER BY id")?;
    let rows = stmt.query_map([], row)?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn remove(conn: &Connection, id: i64) -> Result<()> {
    if conn.execute("DELETE FROM approval_rules WHERE id = ?1", [id])? == 0 {
        return Err(AppError::new("notFound", "No such rule"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_bash_rule_is_two_words_and_a_star() {
        assert_eq!(pattern_for("Bash", &json!({"command": "git diff HEAD~1 -- src"})).as_deref(), Some("git diff *"));
        assert_eq!(pattern_for("Bash", &json!({"command": "ls"})).as_deref(), Some("ls *"));
    }

    #[test]
    fn a_chained_or_empty_command_is_never_remembered() {
        for command in ["git diff && rm -rf /", "cat x | sh", "echo $(whoami)", "ls > out", "", "  "] {
            assert_eq!(pattern_for("Bash", &json!({ "command": command })), None, "{command}");
        }
    }

    #[test]
    fn a_pattern_matches_whole_words_only() {
        assert!(glob_matches("git diff *", "git diff"));
        assert!(glob_matches("git diff *", "git diff HEAD"));
        assert!(!glob_matches("git diff *", "git diffstat"));
        assert!(!glob_matches("git diff *", "git push"));
    }
}
