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
    assert_eq!(w.engine.approval_rules().unwrap(), [rule.clone()]);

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
