//! Findings: what a reviewing agent reports, one problem at a time, through the agent host's `report_finding` tool,
//! on a step with `findings: true`. PR Reviewer shows them on the lines they point to. Parallel reviewers that find the
//! same thing (same place, same title) make one finding, with who found it.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::db::NOW;
use crate::error::{AppError, Result};
use crate::host::protocol::CoreMessage;

use super::steps::{self, Out};

pub const MAX_TITLE: usize = 200;
pub const MAX_TEXT: usize = 4000;
const MAX_PATH: usize = 500;
/// A runaway agent shouldn't fill the database: one step reports at most this many
const MAX_PER_JOB: i64 = 100;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Low,
    Medium,
    High,
}

impl Severity {
    fn as_str(self) -> &'static str {
        match self {
            Severity::Low => "low",
            Severity::Medium => "medium",
            Severity::High => "high",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "low" => Some(Severity::Low),
            "medium" => Some(Severity::Medium),
            "high" => Some(Severity::High),
            _ => None,
        }
    }
}

/// What an agent reports, as the tool takes it.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewFinding {
    pub severity: Severity,
    pub title: String,
    /// A path in the run's folder, with `/`; none for the change as a whole
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub line: Option<u32>,
    #[serde(default)]
    pub end_line: Option<u32>,
    pub body: String,
    /// The code that should replace those lines
    #[serde(default)]
    pub suggestion: Option<String>,
}

/// One finding as the UI, Tracket and PR Reviewer see it.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FindingView {
    /// The first report's id
    pub id: i64,
    pub severity: Severity,
    pub title: String,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub end_line: Option<u32>,
    pub body: String,
    pub suggestion: Option<String>,
    /// The agent types that found it (or the steps, for an agent step without a type), first finder first
    pub found_by: Vec<String>,
    pub job_ids: Vec<String>,
    /// The pull request's head commit it was found at, on a run on a pull request
    pub head_sha: Option<String>,
    pub at: String,
}

/// Characters that hide or reorder text: control characters, zero-width ones, bidi overrides, the soft hyphen
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{00AD}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

fn one_line(text: &str, what: &str, most: usize) -> std::result::Result<String, String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > most || text.chars().any(hidden) {
        return Err(format!("The {what} is one line of 1 to {most} characters"));
    }
    Ok(text.to_string())
}

/// Checks a report and puts it in shape: what the agent can fix gets a message it can act on.
pub fn check(f: NewFinding) -> std::result::Result<NewFinding, String> {
    let title = one_line(&f.title, "title", MAX_TITLE)?;
    let body = f.body.trim().to_string();
    if body.is_empty() || body.chars().count() > MAX_TEXT {
        return Err(format!("The body says what goes wrong and why, in 1 to {MAX_TEXT} characters"));
    }
    let file = match f.file.as_deref().map(|p| p.trim().replace('\\', "/")).filter(|p| !p.is_empty()) {
        None => None,
        Some(p) => {
            let p = p.strip_prefix("./").unwrap_or(&p).to_string();
            let outside = p.starts_with('/') || p.chars().nth(1) == Some(':') || p.split('/').any(|s| s == "..");
            if outside || p.chars().count() > MAX_PATH || p.chars().any(hidden) {
                return Err("The file is a path inside the folder you work in, like src/app.ts".into());
            }
            Some(p)
        }
    };
    if file.is_none() && (f.line.is_some() || f.end_line.is_some()) {
        return Err("A line needs the file it is in".into());
    }
    if f.line == Some(0) || (f.end_line.is_some() && f.line.is_none()) || f.end_line.zip(f.line).is_some_and(|(e, l)| e < l) {
        return Err("Lines count from 1, and endLine is at or after line".into());
    }
    let suggestion = f.suggestion.filter(|s| !s.trim().is_empty());
    if suggestion.as_ref().is_some_and(|s| s.chars().count() > MAX_TEXT) {
        return Err(format!("A suggestion is at most {MAX_TEXT} characters"));
    }
    // PR Reviewer posts a suggestion inside a ``` block: one inside it would end the block early
    if suggestion.as_ref().is_some_and(|s| s.contains("```")) {
        return Err("A suggestion is the replacement code alone, without ``` fences".into());
    }
    Ok(NewFinding { severity: f.severity, title, file, line: f.line, end_line: f.end_line, body, suggestion })
}

/// `report_finding` from a job: kept when the job may report and is still at work.
pub fn on_report(conn: &Connection, request_id: String, job_id: &str, finding: NewFinding, out: &mut Out) -> Result<()> {
    let result = report(conn, job_id, finding);
    out.messages.push(match result {
        Ok(id) => CoreMessage::BoardAnswer { request_id, text: format!("Reported as finding #{id}."), error: false },
        Err(e) => CoreMessage::BoardAnswer { request_id, text: e, error: true },
    });
    Ok(())
}

fn report(conn: &Connection, job_id: &str, finding: NewFinding) -> std::result::Result<i64, String> {
    let fail = |e: AppError| e.message;
    let job = steps::job(conn, job_id).map_err(fail)?.ok_or("No such job")?;
    if !steps::is_active(&job.state) || job.kind != "agent" {
        return Err("Only an agent step at work reports findings".into());
    }
    let run = steps::load_run(conn, &job.run_id).map_err(fail)?;
    if !run.wf.find(&job.step_id).is_some_and(|p| p.step.findings) {
        return Err("This step doesn't report findings".into());
    }
    let count: i64 = conn
        .query_row("SELECT count(*) FROM findings WHERE job_id = ?1", [job_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if count >= MAX_PER_JOB {
        return Err(format!("This step has reported {MAX_PER_JOB} findings, its limit: keep the most important ones for your summary"));
    }
    let f = check(finding)?;
    let agent = super::colleagues::agent_of(&run, &job).unwrap_or_else(|| steps::label(&job.step_id, &job.scope));
    let head = run.pull_request.as_ref().map(|p| p.head_sha.clone());
    conn.execute(
        &format!(
            "INSERT INTO findings (run_id, job_id, agent, severity, title, file, line, end_line, body, suggestion, head_sha, at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, {NOW})"
        ),
        params![run.id, job_id, agent, f.severity.as_str(), f.title, f.file, f.line, f.end_line, f.body, f.suggestion, head],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    let place = f.file.as_deref().map(|p| format!(" in {p}{}", f.line.map(|l| format!(":{l}")).unwrap_or_default())).unwrap_or_default();
    steps::activity(conn, &run.id, Some(job_id), "finding.reported", &format!("{}: {}{place}", f.severity.as_str(), f.title)).map_err(fail)?;
    Ok(id)
}

/// The findings of the job `old`, retried by resuming its session, move to the job that resumed it: that session
/// remembers reporting them and won't again.
pub fn carry_over(conn: &Connection, run_id: &str, old: &steps::Job) -> Result<()> {
    let new: Option<String> = conn
        .query_row(
            "SELECT id FROM jobs WHERE run_id = ?1 AND step_id = ?2 AND scope = ?3 AND superseded = 0 ORDER BY rowid DESC LIMIT 1",
            params![run_id, old.step_id, old.scope],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(new) = new.filter(|n| n != &old.id) {
        conn.execute("UPDATE findings SET job_id = ?1 WHERE job_id = ?2", params![new, old.id])?;
    }
    Ok(())
}

/// How many findings `list` gives, without reading them: what a list of runs shows.
pub fn count(conn: &Connection, run_id: &str) -> Result<usize> {
    Ok(list(conn, run_id)?.len())
}

/// The run's findings, oldest first; a step done again (retried, or sent back) keeps only its latest job's. Reports
/// of the same title at the same place are one finding, with the highest severity any finder gave it.
pub fn list(conn: &Connection, run_id: &str) -> Result<Vec<FindingView>> {
    let mut stmt = conn.prepare(
        "SELECT f.id, f.severity, f.title, f.file, f.line, f.end_line, f.body, f.suggestion, f.agent, f.job_id, f.head_sha, f.at
         FROM findings f JOIN jobs j ON j.id = f.job_id
         WHERE f.run_id = ?1 AND j.superseded = 0 ORDER BY f.id",
    )?;
    let rows = stmt.query_map([run_id], |r| {
        let severity: String = r.get(1)?;
        Ok((
            FindingView {
                id: r.get(0)?,
                severity: Severity::parse(&severity).unwrap_or(Severity::Medium),
                title: r.get(2)?,
                file: r.get(3)?,
                line: r.get(4)?,
                end_line: r.get(5)?,
                body: r.get(6)?,
                suggestion: r.get(7)?,
                found_by: Vec::new(),
                job_ids: Vec::new(),
                head_sha: r.get(10)?,
                at: r.get(11)?,
            },
            r.get::<_, String>(8)?,
            r.get::<_, String>(9)?,
        ))
    })?;
    let mut merged: Vec<FindingView> = Vec::new();
    for row in rows {
        let (f, agent, job_id) = row?;
        let key = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        let same = |m: &&mut FindingView| m.file == f.file && m.line == f.line && key(&m.title) == key(&f.title);
        match merged.iter_mut().find(same) {
            Some(m) => {
                if f.severity > m.severity {
                    // The most severe report says why best
                    (m.severity, m.body, m.suggestion, m.end_line) = (f.severity, f.body, f.suggestion, f.end_line);
                }
                if !m.found_by.contains(&agent) {
                    m.found_by.push(agent);
                }
                if !m.job_ids.contains(&job_id) {
                    m.job_ids.push(job_id);
                }
            }
            None => merged.push(FindingView { found_by: vec![agent], job_ids: vec![job_id], ..f }),
        }
    }
    Ok(merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f() -> NewFinding {
        NewFinding {
            severity: Severity::High,
            title: "Tag without digest".into(),
            file: Some("values/tenant-golf.yaml".into()),
            line: Some(14),
            end_line: None,
            body: "Pin the image by digest.".into(),
            suggestion: None,
        }
    }

    #[test]
    fn a_report_is_put_in_shape() {
        let ok = check(NewFinding { file: Some(".\\values\\a.yaml".into()), title: "  Tag  ".into(), ..f() }).unwrap();
        assert_eq!((ok.file.as_deref(), ok.title.as_str()), (Some("values/a.yaml"), "Tag"));
        assert!(check(NewFinding { file: None, line: None, ..f() }).is_ok());
    }

    #[test]
    fn what_an_agent_must_fix_is_refused_with_a_reason() {
        let bad: [fn(&mut NewFinding); 12] = [
            |x| x.title = "".into(),
            |x| x.title = "a\nb".into(),
            |x| x.body = " ".into(),
            |x| x.file = Some("../secret".into()),
            |x| x.file = Some("C:/Users/x".into()),
            |x| x.file = Some("/etc/passwd".into()),
            |x| x.line = Some(0),
            |x| x.end_line = Some(3),
            |x| (x.file, x.line) = (None, Some(3)),
            |x| x.title = "Tag\u{202E}txt.exe".into(),
            |x| x.file = Some("a\u{200B}b.ts".into()),
            |x| x.suggestion = Some("```\nend\n```".into()),
        ];
        for (i, spoil) in bad.iter().enumerate() {
            let mut x = f();
            spoil(&mut x);
            assert!(check(x).is_err(), "case {i} was accepted");
        }
    }
}
