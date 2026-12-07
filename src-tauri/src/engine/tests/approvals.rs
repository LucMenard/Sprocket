//! Approvals outside a run: the list of everything pending, and "always allow".

use super::*;

fn answers(w: &World, ask: &str) -> Vec<bool> {
    w.fake
        .sent
        .lock()
        .unwrap()
        .iter()
        .filter_map(|m| match m {
            CoreMessage::ToolAnswer { ask_id, behavior, .. } if ask_id == ask => Some(matches!(behavior, Behavior::Allow)),
            _ => None,
        })
        .collect()
}

fn ask(w: &World, job: &str, id: &str, command: &str) {
    w.host(json!({"type": "tool.ask", "askId": id, "jobId": job, "toolName": "Bash", "input": {"command": command}}));
}

#[test]
fn every_pending_approval_is_listed_with_its_run() {
    let w = world();
    let run = w.start();
    let (job, _) = w.last_start();
    ask(&w, &job, "ask-1", "ls");
    let pending = w.engine.pending_approvals().unwrap();
    assert_eq!(pending.len(), 1);
    let p = &pending[0];
    assert_eq!((p.run_id.as_str(), p.ticket_key.as_str(), p.approval.kind.as_str()), (run.id.as_str(), "SIS-244", "tool"));
    assert_eq!(p.step_id.as_deref(), Some("plan"));
    assert_eq!(p.approval.tool_name.as_deref(), Some("Bash"));

    w.engine.decide(&p.approval.id, true, None, "Luc").unwrap();
    assert!(w.engine.pending_approvals().unwrap().is_empty());
}

#[test]
fn always_allow_answers_the_same_command_next_time_without_asking() {
    let w = world();
    w.start();
    let (job, _) = w.last_start();
    ask(&w, &job, "ask-1", "git diff HEAD~1");
    let id = w.engine.pending_approvals().unwrap().remove(0).approval.id;
    let rule = w.engine.decide_with(&id, true, None, "Luc", true).unwrap().expect("a rule");
    assert_eq!((rule.pattern.as_str(), rule.tool_name.as_str(), rule.step_id.as_str()), ("git diff *", "Bash", "plan"));

    ask(&w, &job, "ask-2", "git diff --stat");
    assert!(w.engine.pending_approvals().unwrap().is_empty(), "the second ask needed no one");
    assert_eq!(answers(&w, "ask-2"), [true]);

    // Another command, or the same words chained to something else, still asks
    ask(&w, &job, "ask-3", "git push");
    ask(&w, &job, "ask-4", "git diff && rm -rf /");
    assert_eq!(w.engine.pending_approvals().unwrap().len(), 2);
}

#[test]
fn a_rule_can_be_listed_and_removed() {
    let w = world();
    w.start();
    let (job, _) = w.last_start();
    ask(&w, &job, "ask-1", "ls -la");
    let id = w.engine.pending_approvals().unwrap().remove(0).approval.id;
    let rule = w.engine.decide_with(&id, true, None, "Luc", true).unwrap().unwrap();
    assert_eq!(w.engine.approval_rules().unwrap(), std::slice::from_ref(&rule));

    w.engine.remove_approval_rule(rule.id).unwrap();
    ask(&w, &job, "ask-2", "ls -la");
    assert_eq!(w.engine.pending_approvals().unwrap().len(), 1, "asks again once the rule is gone");
    assert!(w.engine.remove_approval_rule(rule.id).is_err());
}

#[test]
fn only_an_approved_tool_ask_can_be_allowed_always() {
    let w = world();
    w.start();
    let (job, _) = w.last_start();
    ask(&w, &job, "ask-1", "ls");
    let id = w.engine.pending_approvals().unwrap().remove(0).approval.id;
    assert!(w.engine.decide_with(&id, false, None, "Luc", true).is_err());
    // A chained command is approved, but nothing is remembered
    ask(&w, &job, "ask-2", "ls; whoami");
    let chained = w.engine.pending_approvals().unwrap().into_iter().find(|p| p.approval.id != id).unwrap();
    assert!(w.engine.decide_with(&chained.approval.id, true, None, "Luc", true).unwrap().is_none());
    assert!(w.engine.approval_rules().unwrap().is_empty());
}

// ---- Undo: a decision held for a few seconds ----

/// Makes a held decision due now, as if its seconds had passed.
fn pass_the_time(w: &World) {
    let conn = w.engine.db.0.lock().unwrap();
    conn.execute("UPDATE approvals SET hold_until = '2000-01-01T00:00:00.000Z' WHERE hold_until IS NOT NULL", []).unwrap();
}

#[test]
fn a_held_decision_changes_nothing_until_its_time_is_up() {
    let w = world();
    let run = w.start();
    let (job, _) = w.last_start();
    ask(&w, &job, "ask-1", "ls");
    let id = w.engine.pending_approvals().unwrap().remove(0).approval.id;

    let held = w.engine.hold_decision(&id, true, None, "Luc", false, 10).unwrap();
    assert_eq!((held.decision.as_str(), held.by.as_str()), ("approve", "Luc"));
    // Still pending, shown as held, and the agent has not been answered
    let p = w.engine.pending_approvals().unwrap().remove(0);
    assert_eq!(p.approval.held, Some(held));
    assert!(answers(&w, "ask-1").is_empty());
    assert_eq!(w.run(&run.id).state, "waiting");
    // Nothing is due yet
    assert_eq!(w.engine.apply_due_decisions(), 0);

    pass_the_time(&w);
    assert_eq!(w.engine.apply_due_decisions(), 1);
    assert_eq!(answers(&w, "ask-1"), [true]);
    assert!(w.engine.pending_approvals().unwrap().is_empty());
    assert_eq!(w.run(&run.id).state, "running");
}

#[test]
fn undo_takes_a_held_decision_back_and_the_agent_keeps_waiting() {
    let w = world();
    let run = w.start();
    let (job, _) = w.last_start();
    ask(&w, &job, "ask-1", "ls");
    let id = w.engine.pending_approvals().unwrap().remove(0).approval.id;
    w.engine.hold_decision(&id, false, Some("no".into()), "Luc", false, 10).unwrap();

    w.engine.undo_decision(&id, "Luc").unwrap();
    assert_eq!(w.engine.pending_approvals().unwrap()[0].approval.held, None);
    pass_the_time(&w);
    assert_eq!(w.engine.apply_due_decisions(), 0);
    assert!(answers(&w, "ask-1").is_empty());
    assert_eq!(w.run(&run.id).state, "waiting");
    // It can be decided again, and there is nothing left to undo
    assert!(w.engine.undo_decision(&id, "Luc").is_err());
    w.engine.decide(&id, true, None, "Luc").unwrap();
    assert_eq!(answers(&w, "ask-1"), [true]);
}

#[test]
fn a_held_approval_cannot_be_decided_again_or_held_twice_but_undone_first() {
    let w = world();
    w.start();
    let (job, _) = w.last_start();
    ask(&w, &job, "ask-1", "ls");
    let id = w.engine.pending_approvals().unwrap().remove(0).approval.id;
    w.engine.hold_decision(&id, true, None, "Luc", false, 10).unwrap();
    assert!(w.engine.decide(&id, false, None, "Someone else").is_err(), "a direct decision can't slip past the hold");
    assert!(w.engine.hold_decision(&id, false, None, "Someone else", false, 10).is_err());
    w.engine.undo_decision(&id, "Luc").unwrap();
    assert!(w.engine.hold_decision(&id, false, None, "Someone else", false, 10).is_ok());
}

#[test]
fn undo_after_the_decision_was_applied_is_a_conflict() {
    let w = world();
    w.start();
    let (job, _) = w.last_start();
    ask(&w, &job, "ask-1", "ls");
    let id = w.engine.pending_approvals().unwrap().remove(0).approval.id;
    w.engine.hold_decision(&id, true, None, "Luc", false, 5).unwrap();
    pass_the_time(&w);
    w.engine.apply_due_decisions();
    assert_eq!(w.engine.undo_decision(&id, "Luc").unwrap_err().kind, "conflict");
}

#[test]
fn always_is_remembered_when_the_hold_is_applied_not_before() {
    let w = world();
    w.start();
    let (job, _) = w.last_start();
    ask(&w, &job, "ask-1", "git diff HEAD");
    let id = w.engine.pending_approvals().unwrap().remove(0).approval.id;
    w.engine.hold_decision(&id, true, None, "Luc", true, 10).unwrap();
    assert!(w.engine.approval_rules().unwrap().is_empty(), "undo would leave a rule behind otherwise");
    pass_the_time(&w);
    w.engine.apply_due_decisions();
    assert_eq!(w.engine.approval_rules().unwrap().len(), 1);
}

#[test]
fn the_hold_is_bounded_and_a_cancelled_run_drops_it() {
    let w = world();
    let run = w.start();
    let (job, _) = w.last_start();
    ask(&w, &job, "ask-1", "ls");
    let id = w.engine.pending_approvals().unwrap().remove(0).approval.id;
    for seconds in [0, 31] {
        assert_eq!(w.engine.hold_decision(&id, true, None, "Luc", false, seconds).unwrap_err().kind, "invalid");
    }
    assert!(w.engine.hold_decision(&id, false, None, "Luc", true, 5).is_err(), "never always on a rejection");
    w.engine.hold_decision(&id, true, None, "Luc", false, 5).unwrap();
    w.engine.cancel_run(&run.id, "Luc").unwrap();
    pass_the_time(&w);
    assert_eq!(w.engine.apply_due_decisions(), 0, "the approval expired with its run");
}

#[test]
fn a_held_decision_does_not_survive_a_restart() {
    let w = world();
    w.start();
    let (job, _) = w.last_start();
    ask(&w, &job, "ask-1", "ls");
    let id = w.engine.pending_approvals().unwrap().remove(0).approval.id;
    w.engine.hold_decision(&id, true, None, "Luc", false, 10).unwrap();
    w.engine.recover().unwrap();
    let still_held: i64 = w.engine.db.0.lock().unwrap().query_row("SELECT count(*) FROM approvals WHERE hold_until IS NOT NULL", [], |r| r.get(0)).unwrap();
    assert_eq!(still_held, 0);
}

// ---- Talking to an agent from an app: say, transcript ----

fn said_to(w: &World, job: &str) -> Vec<String> {
    w.fake
        .sent
        .lock()
        .unwrap()
        .iter()
        .filter_map(|m| match m {
            CoreMessage::JobSay { job_id, text } if job_id == job => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn activity_details(w: &World, what: &str) -> Vec<String> {
    w.engine.activity(50).unwrap().into_iter().filter(|a| a.what == what).map(|a| a.detail.unwrap_or_default()).collect()
}

#[test]
fn an_app_can_talk_to_a_working_agent_and_the_log_says_who() {
    let w = world();
    w.start();
    let (job, _) = w.last_start();
    w.engine.say_from_app(&job, "  Why that file?  ", "Luc").unwrap();
    assert_eq!(said_to(&w, &job), ["Why that file?"]);
    assert_eq!(activity_details(&w, "talk.said"), ["Luc: Why that file?"]);
    assert_eq!(w.engine.say_from_app(&job, "   ", "Luc").unwrap_err().kind, "invalid");
    assert_eq!(w.engine.say_from_app("nope", "hi", "Luc").unwrap_err().kind, "notFound");
}

#[test]
fn nobody_can_talk_to_the_agent_of_a_pull_request_from_an_app() {
    let w = world();
    super::pull_requests::start_review(&w);
    let (job, _) = w.last_start();
    assert_eq!(w.engine.say_from_app(&job, "Change it", "LeafDiff").unwrap_err().kind, "invalid");
    assert!(said_to(&w, &job).is_empty());
    // Sprocket's own screens still can
    w.engine.say_to_job(&job, "Why?").unwrap();
    assert_eq!(said_to(&w, &job), ["Why?"]);
}

#[test]
fn the_transcript_is_numbered_and_after_gives_only_what_is_new() {
    let w = world();
    w.start();
    let (job, _) = w.last_start();
    w.host(json!({"type": "job.message", "jobId": job, "message": {"type": "assistant", "message": {"content": [
        {"type": "text", "text": "Reading the code."},
        {"type": "tool_use", "id": "t1", "name": "Grep", "input": {"pattern": "fn main"}}
    ]}}}));
    w.host(json!({"type": "job.message", "jobId": job, "message": {"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "t1", "content": "x"}]}}}));
    w.engine.say_from_app(&job, "Stop at the parser", "Luc").unwrap();
    // The host echoes a live message into the transcript
    w.host(json!({"type": "job.message", "jobId": job, "message": {"type": "user", "sprocket": "you", "message": {"role": "user", "content": "Stop at the parser"}}}));

    let t = w.engine.transcript(&job, 0).unwrap();
    let seen: Vec<_> = t.lines.iter().map(|l| (l.seq, l.role, l.text.as_str())).collect();
    assert_eq!(seen, [(1, "agent", "Reading the code."), (2, "tool", "Grep · fn main"), (3, "you", "Stop at the parser")]);
    assert_eq!(t.working, "working");
    assert_eq!(w.engine.transcript(&job, 2).unwrap().lines.len(), 1);
    assert!(w.engine.transcript(&job, 3).unwrap().lines.is_empty());
    assert_eq!(w.engine.transcript("nope", 0).unwrap_err().kind, "notFound");
}

#[test]
fn an_agent_waiting_for_a_decision_is_waiting_and_an_ended_one_is_idle() {
    let w = world();
    w.start();
    let (job, _) = w.last_start();
    ask(&w, &job, "ask-1", "ls");
    assert_eq!(w.engine.transcript(&job, 0).unwrap().working, "waiting");
    let id = w.engine.pending_approvals().unwrap().remove(0).approval.id;
    w.engine.decide(&id, true, None, "Luc").unwrap();
    assert_eq!(w.engine.transcript(&job, 0).unwrap().working, "working");
    w.end(&job, "done");
    assert_eq!(w.engine.transcript(&job, 0).unwrap().working, "idle");
}

#[test]
fn a_chat_after_the_step_ended_joins_the_steps_conversation() {
    let w = world();
    let run = w.start();
    let (job, _) = w.last_start();
    w.host(json!({"type": "job.started", "jobId": job, "sdkSessionId": "sess-1"}));
    w.host(json!({"type": "job.message", "jobId": job, "message": {"type": "assistant", "message": {"content": [{"type": "text", "text": "Done."}]}}}));
    w.end(&job, "done");
    w.engine.say_from_app(&job, "And the tests?", "Luc").unwrap();
    let chat = w
        .fake
        .sent
        .lock()
        .unwrap()
        .iter()
        .find_map(|m| match m {
            CoreMessage::JobResume { job_id, .. } => Some(job_id.clone()),
            _ => None,
        })
        .expect("a chat resumes the session");
    w.host(json!({"type": "job.message", "jobId": chat, "message": {"type": "assistant", "message": {"content": [{"type": "text", "text": "Passing."}]}}}));

    // Asked through the step or through its chat, it is the same conversation
    for id in [&job, &chat] {
        let t = w.engine.transcript(id, 0).unwrap();
        assert_eq!((t.job_id.as_str(), t.run_id.as_str()), (job.as_str(), run.id.as_str()));
        let texts: Vec<_> = t.lines.iter().map(|l| (l.role, l.text.as_str())).collect();
        assert_eq!(texts, [("agent", "Done."), ("you", "And the tests?"), ("agent", "Passing.")]);
        assert_eq!(t.working, "working");
    }
}
