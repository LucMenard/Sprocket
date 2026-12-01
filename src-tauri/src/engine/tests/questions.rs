//! Questions: a read-only agent session outside any run, its answer as it comes, follow-ups, and asking a job's agent.

use super::*;
use crate::agent::AskPolicy;

fn ask(w: &World, body: serde_json::Value) -> Result<QuestionView> {
    w.engine.ask(serde_json::from_value(body).unwrap())
}

fn plain(w: &World) -> serde_json::Value {
    json!({"agentType": "code-reviewer", "folder": w.folder, "context": "values/golf.yaml:14 tag: \"0.7.1\"", "question": "Why pin by digest?", "askedBy": "Luc"})
}

/// The last message of the kind `pick` takes.
fn last<T>(w: &World, pick: impl Fn(&CoreMessage) -> Option<T>) -> T {
    w.fake.sent.lock().unwrap().iter().rev().find_map(pick).expect("a message of that kind")
}

#[test]
fn a_question_is_one_read_only_session_and_its_answer_comes_as_it_works() {
    let w = world();
    let q = ask(&w, plain(&w)).unwrap();
    assert_eq!((q.state.as_str(), q.turns.len(), q.asked_by.as_str()), ("running", 1, "Luc"));
    let (id, prompt, agent) = last(&w, |m| match m {
        CoreMessage::JobStart { job_id, prompt, agent, .. } => Some((job_id.clone(), prompt.clone(), agent.clone())),
        _ => None,
    });
    assert_eq!(id, format!("{}~1", q.id));
    assert!(prompt.contains("Why pin by digest?") && prompt.contains("values/golf.yaml:14"), "{prompt}");
    assert_eq!((agent.ask, agent.read_only, agent.tools.clone(), agent.mcp.len()), (AskPolicy::Never, true, vec!["Read".to_string(), "Grep".into(), "Glob".into()], 0));
    assert!(agent.limits.is_some() && agent.allow_bash.is_empty() && agent.user_settings_only && agent.folder_only);

    w.host(json!({"type": "job.started", "jobId": id, "sdkSessionId": "s-q"}));
    w.host(json!({"type": "job.message", "jobId": id, "message": {"type": "assistant", "message": {"content": [{"type": "text", "text": "Looking at the chart…"}]}}}));
    let qid = q.id.clone();
    assert_eq!(w.engine.question(&qid).unwrap().turns[0].answer.as_deref(), Some("Looking at the chart…"));
    w.host(json!({"type": "job.ended", "jobId": id, "result": "success", "output": "So every tenant pulls the same build.", "costUsd": 0.02}));
    let q = w.engine.question(&qid).unwrap();
    assert_eq!((q.state.as_str(), q.turns[0].answer.as_deref(), q.cost_usd), ("done", Some("So every tenant pulls the same build."), 0.02));
    // Not a run: none was made
    assert!(w.engine.runs(None).unwrap().is_empty());
}

#[test]
fn a_follow_up_continues_the_same_session_once_the_answer_is_in() {
    let w = world();
    let id = ask(&w, plain(&w)).unwrap().id;
    let turn1 = format!("{id}~1");
    w.host(json!({"type": "job.started", "jobId": turn1, "sdkSessionId": "s-q"}));
    let busy = w.engine.follow_up(&id, "And for the sidecar?").unwrap_err();
    assert_eq!(busy.kind, "conflict");
    w.host(json!({"type": "job.ended", "jobId": turn1, "result": "success", "output": "Because…", "costUsd": 0.01}));
    let q = w.engine.follow_up(&id, "And for the sidecar?").unwrap();
    assert_eq!((q.state.as_str(), q.turns.len(), q.turns[1].answer.clone()), ("running", 2, None));
    let (session, prompt) = last(&w, |m| match m {
        CoreMessage::JobResume { job_id, sdk_session_id, prompt, .. } if *job_id == format!("{id}~2") => Some((sdk_session_id.clone(), prompt.clone())),
        _ => None,
    });
    assert_eq!((session.as_str(), prompt.as_str()), ("s-q", "And for the sidecar?"));
}

#[test]
fn asking_a_reviewer_about_its_work_forks_its_session_on_the_pull_request() {
    let w = world();
    let run = w
        .engine
        .start_run(StartRun {
            workflow: "review-a-pull-request".into(),
            ticket: None,
            pull_request: Some(PullRequestRef {
                repo: "acme/shop".into(),
                number: 412,
                title: "Bump the image".into(),
                url: "https://github.com/acme/shop/pull/412".into(),
                head_sha: "3f9c2e1a4b5c6d7e8f90a1b2c3d4e5f6a7b8c9d0".into(),
                base_ref: "main".into(),
                host: None,
                kind: None,
            }),
            folder: w.folder.clone(),
            started_by: "PR Reviewer: Luc".into(),
            request: None,
        })
        .unwrap();
    let reviewer = w.run(&run.id).jobs.into_iter().find(|j| j.step_id == "code_review").unwrap().id;
    let never_started = ask(&w, json!({"agentType": "code-reviewer", "question": "Why?", "fromJob": reviewer})).unwrap_err();
    assert_eq!(never_started.kind, "conflict");
    w.host(json!({"type": "job.started", "jobId": reviewer, "sdkSessionId": "s-review"}));

    // The folder given is ignored: the session lives in the run's
    let q = ask(&w, json!({"agentType": "code-reviewer", "folder": "C:/elsewhere", "question": "Why is this high?", "fromJob": reviewer})).unwrap();
    assert_eq!((q.from_job.as_deref(), q.pull_request.as_ref().map(|p| p.number)), (Some(reviewer.as_str()), Some(412)));
    let (session, cwd, prompt, agent) = last(&w, |m| match m {
        CoreMessage::JobFork { sdk_session_id, cwd, prompt, agent, .. } => Some((sdk_session_id.clone(), cwd.clone(), prompt.clone(), agent.clone())),
        _ => None,
    });
    assert_eq!((session.as_str(), cwd), ("s-review", w.run(&run.id).folder));
    assert!(prompt.starts_with("GitHub pull request acme/shop#412") && prompt.contains("don't go on with your step"), "{prompt}");
    assert!(agent.user_settings_only && agent.folder_only && !agent.findings);
    // The reviewer's job is untouched
    assert_eq!(w.run(&run.id).jobs.iter().find(|j| j.id == reviewer).unwrap().state, "running");
}

#[test]
fn a_question_stops_when_asked_and_when_the_host_goes() {
    let w = world();
    let a = ask(&w, plain(&w)).unwrap().id;
    let b = ask(&w, plain(&w)).unwrap().id;
    assert_eq!(w.engine.cancel_question(&a).unwrap().state, "stopped");
    assert_eq!(last(&w, |m| match m { CoreMessage::JobStop { job_id } => Some(job_id.clone()), _ => None }), format!("{a}~1"));
    // What the stopped session says after doesn't bring it back
    w.host(json!({"type": "job.ended", "jobId": format!("{a}~1"), "result": "stopped", "output": null, "costUsd": 0.01}));
    assert_eq!(w.engine.question(&a).unwrap().state, "stopped");
    w.engine.on_host(HostEvent::Exited);
    assert_eq!(w.engine.question(&b).unwrap().state, "interrupted");
}

#[test]
fn what_cant_be_asked_is_refused() {
    let w = world();
    assert_eq!(ask(&w, json!({"agentType": "nobody", "folder": w.folder, "question": "?"})).unwrap_err().kind, "notFound");
    let long = "x".repeat(4001);
    assert_eq!(ask(&w, json!({"agentType": "code-reviewer", "folder": w.folder, "question": long})).unwrap_err().kind, "invalid");
    assert_eq!(ask(&w, json!({"agentType": "code-reviewer", "folder": "not/absolute", "question": "?"})).unwrap_err().kind, "invalid");
    for _ in 0..4 {
        ask(&w, plain(&w)).unwrap();
    }
    assert_eq!(ask(&w, plain(&w)).unwrap_err().kind, "busy");
    w.fake.down.store(true, Ordering::SeqCst);
    assert_eq!(w.engine.follow_up("missing", "?").unwrap_err().kind, "notFound");
}

#[test]
fn a_stopped_turns_late_end_doesnt_touch_the_follow_up() {
    let w = world();
    let id = ask(&w, plain(&w)).unwrap().id;
    w.host(json!({"type": "job.started", "jobId": format!("{id}~1"), "sdkSessionId": "s-q"}));
    w.engine.cancel_question(&id).unwrap();
    w.engine.follow_up(&id, "Shorter, please?").unwrap();
    // The first turn's session ends only now
    w.host(json!({"type": "job.message", "jobId": format!("{id}~1"), "message": {"type": "assistant", "message": {"content": [{"type": "text", "text": "late"}]}}}));
    w.host(json!({"type": "job.ended", "jobId": format!("{id}~1"), "result": "stopped", "output": null, "costUsd": 0.03}));
    let q = w.engine.question(&id).unwrap();
    assert_eq!((q.state.as_str(), q.turns[1].answer.clone(), q.cost_usd), ("running", None, 0.03));
    w.host(json!({"type": "job.ended", "jobId": format!("{id}~2"), "result": "success", "output": "Pin it.", "costUsd": 0.01}));
    let q = w.engine.question(&id).unwrap();
    assert_eq!((q.state.as_str(), q.turns[1].answer.as_deref()), ("done", Some("Pin it.")));
}

#[test]
fn follow_ups_count_toward_the_limit_and_a_lost_session_stops_counting() {
    let w = world();
    let first = ask(&w, plain(&w)).unwrap().id;
    w.host(json!({"type": "job.started", "jobId": format!("{first}~1"), "sdkSessionId": "s-1"}));
    w.host(json!({"type": "job.ended", "jobId": format!("{first}~1"), "result": "success", "output": "A.", "costUsd": 0.01}));
    let others: Vec<String> = (0..4).map(|_| ask(&w, plain(&w)).unwrap().id).collect();
    assert_eq!(w.engine.follow_up(&first, "More?").unwrap_err().kind, "busy");
    // One of them never came back: after a quarter of an hour it no longer holds a place
    w.engine
        .db
        .0
        .lock()
        .unwrap()
        .execute("UPDATE question_turns SET at = '2000-01-01T00:00:00.000Z' WHERE question_id = ?1", [&others[0]])
        .unwrap();
    assert!(w.engine.follow_up(&first, "More?").is_ok());
}

#[test]
fn a_fork_that_kept_the_jobs_own_session_is_stopped() {
    let w = world();
    let run = w
        .engine
        .start_run(StartRun {
            workflow: "review-a-change".into(),
            ticket: None,
            pull_request: None,
            folder: w.folder.clone(),
            started_by: "Luc".into(),
            request: None,
        })
        .unwrap();
    let job = w.run(&run.id).jobs[0].id.clone();
    w.host(json!({"type": "job.started", "jobId": job, "sdkSessionId": "s-job"}));
    let q = ask(&w, json!({"agentType": "code-reviewer", "question": "Why?", "fromJob": job})).unwrap();
    w.host(json!({"type": "job.started", "jobId": format!("{}~1", q.id), "sdkSessionId": "s-job"}));
    let q = w.engine.question(&q.id).unwrap();
    assert_eq!(q.state, "failed");
    assert_eq!(last(&w, |m| match m { CoreMessage::JobStop { job_id } => Some(job_id.clone()), _ => None }), format!("{}~1", q.id));
    assert_eq!(ask(&w, json!({"agentType": "code-reviewer", "question": "Why?", "fromJob": run.id})).unwrap_err().kind, "notFound");
}
