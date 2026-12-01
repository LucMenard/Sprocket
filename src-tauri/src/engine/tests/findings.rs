//! Findings: reviewers report them one at a time, the run keeps them, the same report from two reviewers is one.

use super::*;
use crate::engine::findings::Severity;

fn pr() -> PullRequestRef {
    PullRequestRef {
        repo: "acme/shop".into(),
        number: 412,
        title: "Bump the image".into(),
        url: "https://github.com/acme/shop/pull/412".into(),
        head_sha: "3f9c2e1a4b5c6d7e8f90a1b2c3d4e5f6a7b8c9d0".into(),
        base_ref: "main".into(),
        host: None,
        kind: None,
    }
}

/// Starts the shipped review on a pull request: its two reviewers start at once.
fn review(w: &World) -> (RunView, String, String) {
    let run = w
        .engine
        .start_run(StartRun {
            workflow: "review-a-pull-request".into(),
            ticket: None,
            pull_request: Some(pr()),
            folder: w.folder.clone(),
            started_by: "PR Reviewer: Luc".into(),
            request: None,
        })
        .unwrap();
    let run = w.run(&run.id);
    let job = |step: &str| run.jobs.iter().find(|j| j.step_id == step).map(|j| j.id.clone()).expect(step);
    let (code, security) = (job("code_review"), job("security_review"));
    (run, code, security)
}

fn report(w: &World, request: &str, job: &str, finding: serde_json::Value) -> (String, bool) {
    w.host(json!({"type": "finding.report", "requestId": request, "jobId": job, "finding": finding}));
    w.board_answer(request)
}

fn tag(severity: &str, title: &str) -> serde_json::Value {
    json!({"severity": severity, "title": title, "file": "values/golf.yaml", "line": 14, "body": "Pin the image by digest."})
}

#[test]
fn reviewing_steps_get_the_tool_and_are_told_to_use_it() {
    let w = world();
    let (_, code, security) = review(&w);
    for job in [&code, &security] {
        assert!(w.spec_of(job).findings);
        let prompt = w.starts().into_iter().find(|s| &s.0 == job).unwrap().1;
        assert!(prompt.contains("report_finding"), "{prompt}");
    }
}

#[test]
fn the_same_finding_from_two_reviewers_is_one_with_both_finders() {
    let w = world();
    let (run, code, security) = review(&w);
    assert_eq!(report(&w, "r1", &code, tag("medium", "Tag without digest")), ("Reported as finding #1.".into(), false));
    assert!(!report(&w, "r2", &security, tag("high", "tag without DIGEST")).1);
    assert!(!report(&w, "r3", &security, json!({"severity": "low", "title": "No changelog entry", "body": "Add a line."})).1);

    let findings = w.run(&run.id).findings;
    assert_eq!(findings.len(), 2);
    let tag = &findings[0];
    assert_eq!((tag.severity, tag.found_by.clone()), (Severity::High, vec!["code-reviewer".to_string(), "security-reviewer".to_string()]));
    assert_eq!((tag.file.as_deref(), tag.line, tag.head_sha.as_deref()), (Some("values/golf.yaml"), Some(14), Some(pr().head_sha.as_str())));
    assert_eq!(findings[1].file, None);
    assert_eq!(w.engine.findings(&run.id).unwrap(), findings);
}

#[test]
fn a_report_the_core_cant_keep_gets_a_reason_back() {
    let w = world();
    let (run, code, _) = review(&w);
    let (why, error) = report(&w, "r1", &code, json!({"severity": "high", "title": "x", "file": "../../secret", "body": "y"}));
    assert!(error && why.contains("inside the folder"), "{why}");
    // A step without `findings: true` has no business reporting
    let (why, error) = report(&w, "r2", "no-such-job", tag("low", "x"));
    assert!(error, "{why}");
    w.end(&code, "Fine.");
    let (why, error) = report(&w, "r3", &code, tag("low", "late"));
    assert!(error && why.contains("at work"), "{why}");
    assert!(w.run(&run.id).findings.is_empty());
}

#[test]
fn a_step_without_findings_cant_report_and_lists_of_runs_carry_a_count() {
    let w = world();
    let (run, code, security) = review(&w);
    report(&w, "r1", &code, tag("high", "Tag without digest"));
    w.end(&code, "One high finding: Tag without digest.");
    w.end(&security, "Nothing.");
    let summary = w.run(&run.id).jobs.into_iter().find(|j| j.step_id == "summary").expect("the summary started").id;
    assert!(!w.spec_of(&summary).findings);
    let (why, error) = report(&w, "r2", &summary, tag("low", "x"));
    assert!(error && why.contains("doesn't report findings"), "{why}");

    let listed = w.engine.pull_request_runs("acme/shop#412").unwrap();
    assert_eq!((listed[0].finding_count, listed[0].findings.len()), (1, 0));
}

#[test]
fn the_most_severe_report_says_why_and_spacing_doesnt_split_a_finding() {
    let w = world();
    let (run, code, security) = review(&w);
    report(&w, "r1", &code, json!({"severity": "medium", "title": "Tag  without digest", "file": "values/golf.yaml", "line": 14, "body": "Medium reason."}));
    report(&w, "r2", &security, json!({"severity": "high", "title": "tag without digest", "file": "values/golf.yaml", "line": 14, "body": "High reason."}));
    report(&w, "r3", &security, json!({"severity": "high", "title": "tag without digest", "file": "values/golf.yaml", "line": 15, "body": "Another line."}));
    let findings = w.run(&run.id).findings;
    assert_eq!(findings.len(), 2);
    assert_eq!((findings[0].severity, findings[0].body.as_str()), (Severity::High, "High reason."));
}

#[test]
fn a_retried_reviewer_that_resumes_its_session_keeps_what_it_reported() {
    let w = world();
    let (run, code, _) = review(&w);
    w.host(json!({"type": "job.started", "jobId": code, "sdkSessionId": "s-1"}));
    report(&w, "r1", &code, tag("high", "Tag without digest"));
    w.engine.on_host(HostEvent::Exited);
    w.engine.retry_job(&code).unwrap();
    let again = w.run(&run.id).jobs.into_iter().rev().find(|j| j.step_id == "code_review").unwrap().id;
    assert_ne!(again, code);
    let findings = w.run(&run.id).findings;
    assert_eq!((findings.len(), findings[0].job_ids.clone()), (1, vec![again]));
}
