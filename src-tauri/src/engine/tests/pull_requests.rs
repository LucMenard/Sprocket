//! Runs on a GitHub pull request (LeafDiff): what they keep, how they are found, what their agents get.

use super::*;

const REVIEW_PR: &str = "name: Review a pull request
offerForPullRequests: true
maxParallelRuns: 2
agents:
  reviewer:
    model: claude-opus-5-5
    ask: before-writes
    tools: [Read, Grep, Bash]
    allowBash: ['git diff *', 'git log *']
steps:
- id: review
  agent: reviewer
  instructions: Review pull request {{ pr.number }} against {{ pr.baseRef }}.
";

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

fn with_review(w: &World) {
    let dir = std::path::Path::new(&w.folder).join("workflows");
    std::fs::write(dir.join("review-pr.yaml"), REVIEW_PR).unwrap();
}

fn start(w: &World, workflow: &str, ticket: Option<TicketRef>, pull_request: Option<PullRequestRef>) -> Result<RunView> {
    w.engine.start_run(StartRun {
        workflow: workflow.into(),
        ticket,
        pull_request,
        folder: w.folder.clone(),
        started_by: "LeafDiff: Luc".into(),
        request: None,
    })
}

#[test]
fn a_run_on_a_pull_request_is_found_by_it_and_not_shown_as_a_ticket() {
    let w = world();
    with_review(&w);
    let run = start(&w, "review-pr", None, Some(pr())).unwrap();
    assert_eq!((run.ticket.is_none(), run.pull_request.as_ref()), (true, Some(&pr())));

    let found = w.engine.pull_request_runs("acme/shop#412").unwrap();
    assert_eq!(found.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), [run.id.as_str()]);
    assert!(w.engine.pull_request_runs("acme/shop#413").unwrap().is_empty());
    // Tracket lists tickets only
    assert!(w.engine.tickets().unwrap().is_empty());
}

#[test]
fn its_agents_read_the_pull_request_and_load_only_the_users_settings() {
    let w = world();
    with_review(&w);
    start(&w, "review-pr", None, Some(pr())).unwrap();
    let (job, prompt) = w.last_start();
    assert!(prompt.starts_with("GitHub pull request acme/shop#412: Bump the image"), "{prompt}");
    assert!(prompt.contains("git diff origin/main...HEAD"), "{prompt}");
    assert!(prompt.contains("Review pull request 412 against main."), "{prompt}");
    let spec = w.spec_of(&job);
    assert!(spec.user_settings_only);
    assert_eq!(spec.allow_bash, ["git diff *", "git log *"]);
}

/// What LeafDiff's Fix starts: a workflow that runs what it is asked, on a pull request.
#[test]
fn a_fix_on_a_pull_request_is_a_run_with_a_request_asked_before_every_change() {
    let w = world();
    with_review(&w);
    let dir = std::path::Path::new(&w.folder).join("workflows");
    std::fs::write(
        dir.join("fix-pr.yaml"),
        "name: Fix on a pull request\nofferForPullRequests: true\nforRequests: true\nagents:\n  fixer:\n    model: claude-sonnet-5-5\n    ask: never\n    tools: [Read, Edit]\nsteps:\n- id: fix\n  agent: fixer\n",
    )
    .unwrap();
    let fix = |request: Option<&str>| {
        w.engine.start_run(StartRun {
            workflow: "fix-pr".into(),
            ticket: None,
            pull_request: Some(pr()),
            folder: w.folder.clone(),
            // As a LeafDiff from before its rename says it: who started a run is kept as sent
            started_by: "Difflet: Luc".into(),
            request: request.map(str::to_string),
        })
    };
    assert!(fix(None).unwrap_err().message.contains("say what you want done"));
    let run = fix(Some("Fix this review finding.\n\nThe tag is not pinned")).unwrap();
    assert_eq!(run.request.as_deref(), Some("Fix this review finding.\n\nThe tag is not pinned"));
    assert_eq!(run.started_by, "Difflet: Luc");
    let (job, prompt) = w.last_start();
    assert!(prompt.starts_with("GitHub pull request acme/shop#412"), "{prompt}");
    assert!(prompt.contains("## What was asked\n\nFix this review finding."), "{prompt}");
    // Someone else's code: nothing is changed unasked, whatever the agent type says
    let spec = w.spec_of(&job);
    assert!(spec.user_settings_only);
    assert_eq!(spec.ask, crate::agent::AskPolicy::BeforeWrites);
    // Found with the pull request's reviews, and told apart by its request
    let review = start(&w, "review-pr", None, Some(pr())).unwrap();
    let found = w.engine.pull_request_runs("acme/shop#412").unwrap();
    let requests: Vec<_> = found.iter().map(|r| (r.id.as_str(), r.request.is_some())).collect();
    assert!(requests.contains(&(run.id.as_str(), true)) && requests.contains(&(review.id.as_str(), false)), "{requests:?}");
}

#[test]
fn a_ticket_run_keeps_the_folders_settings() {
    let w = world();
    w.start();
    let (job, _) = w.last_start();
    assert!(!w.spec_of(&job).user_settings_only);
}

#[test]
fn only_workflows_offered_for_pull_requests_run_on_one_and_never_with_a_ticket() {
    let w = world();
    with_review(&w);
    let not_offered = start(&w, "fix-a-bug", None, Some(pr())).unwrap_err();
    assert!(not_offered.message.contains("isn't offered for pull requests"), "{}", not_offered.message);

    let ticket = TicketRef { key: "SIS-1".into(), title: "t".into(), url: "u".into() };
    let both = start(&w, "review-pr", Some(ticket), Some(pr())).unwrap_err();
    assert!(both.message.contains("not both"), "{}", both.message);

    let bad = start(&w, "review-pr", None, Some(PullRequestRef { base_ref: "main; rm -rf /".into(), ..pr() })).unwrap_err();
    assert_eq!(bad.kind, "invalid");
}

#[test]
fn a_pull_request_run_stays_on_someone_elses_code_even_if_its_record_cant_be_read() {
    let w = world();
    with_review(&w);
    let run = start(&w, "review-pr", None, Some(pr())).unwrap();
    let conn = w.engine.db.0.lock().unwrap();
    conn.execute("UPDATE runs SET pull_request = '{\"broken\": true}' WHERE id = ?1", [&run.id]).unwrap();
    let row = steps::load_run(&conn, &run.id).unwrap();
    let spec = steps::agent_spec(&row, "reviewer").unwrap();
    assert!(row.pull_request.is_none() && spec.user_settings_only);
}

#[test]
fn on_a_pull_request_an_agent_set_to_never_asks_before_writes() {
    let w = world();
    let dir = std::path::Path::new(&w.folder).join("workflows");
    std::fs::write(dir.join("review-pr.yaml"), REVIEW_PR.replace("ask: before-writes", "ask: never")).unwrap();
    start(&w, "review-pr", None, Some(pr())).unwrap();
    let (job, _) = w.last_start();
    assert_eq!(w.spec_of(&job).ask, crate::agent::AskPolicy::BeforeWrites);
}

#[test]
fn always_allow_is_never_remembered_on_a_pull_request() {
    let w = world();
    with_review(&w);
    start(&w, "review-pr", None, Some(pr())).unwrap();
    let (job, _) = w.last_start();
    w.host(json!({"type": "tool.ask", "askId": "a1", "jobId": job, "toolName": "Bash", "input": {"command": "ls"}}));
    let id = w.engine.pending_approvals().unwrap().remove(0).approval.id;
    assert!(w.engine.decide_with(&id, true, None, "Luc", true).unwrap().is_none());
    assert!(w.engine.approval_rules().unwrap().is_empty());
    w.host(json!({"type": "tool.ask", "askId": "a2", "jobId": job, "toolName": "Bash", "input": {"command": "ls"}}));
    assert_eq!(w.engine.pending_approvals().unwrap().len(), 1, "it asks again");
}

/// A review of a pull request is running (its first job is the last one started).
pub(super) fn start_review(w: &World) {
    with_review(w);
    start(w, "review-pr", None, Some(pr())).unwrap();
}
