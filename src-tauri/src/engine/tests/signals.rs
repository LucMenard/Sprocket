//! Signals: what went wrong for an agent type, read back from its runs.

use super::*;
use crate::engine::signals::RUNS_MAX;

impl World {
    fn signals(&self, agent: &str) -> Vec<Signal> {
        self.engine.signals().unwrap().remove(agent).unwrap_or_default()
    }
}

#[test]
fn a_rejection_a_refused_tool_and_a_failure_are_signals_of_the_agent_type() {
    let w = world();
    let run = w.start();
    let (plan, _) = w.last_start();
    w.end(&plan, "plan A");
    let gate = w.run(&run.id).approvals[0].id.clone();
    w.engine.decide(&gate, false, Some("Also update the docs".into()), "Luc").unwrap();

    // The planner again: it wants a tool someone refuses, then fails
    let (again, _) = w.last_start();
    w.host(json!({"type": "tool.ask", "askId": "ask-1", "jobId": again, "toolName": "Bash", "input": {"command": "rm -rf build"}}));
    let ask = w.run(&run.id).approvals[0].id.clone();
    w.engine.decide(&ask, false, Some("Never delete build output".into()), "Luc").unwrap();
    w.fail(&again);

    let signals = w.signals("planner");
    let of = |kind: &str| signals.iter().find(|s| s.kind == kind).unwrap_or_else(|| panic!("no {kind} signal"));
    assert_eq!(signals.len(), 3);
    let rejection = of("rejection");
    assert_eq!((rejection.text.as_str(), rejection.context.as_deref(), rejection.step.as_deref()), ("Also update the docs", Some("plan A"), Some("plan")));
    assert_eq!((rejection.run_number, rejection.ticket_key.as_deref()), (1, Some("SIS-244")));
    assert_eq!(rejection.id, format!("gate:{gate}"));
    let refused = of("toolDenied");
    assert_eq!(refused.text, "Never delete build output");
    assert!(refused.context.as_deref().unwrap().starts_with("Bash: ") && refused.context.as_deref().unwrap().contains("rm -rf build"));
    let failure = of("failure");
    assert_eq!((failure.text.as_str(), failure.context.as_deref()), ("boom", Some("Attempt 2")));
    // Retrying the step keeps the failure: the job that failed stays, superseded
    w.engine.retry_job(&again).unwrap();
    assert_eq!(w.signals("planner").iter().filter(|s| s.kind == "failure").count(), 1);
    // The builder never ran: nothing is put down to it
    assert!(w.signals("builder").is_empty());
}

#[test]
fn blocking_findings_are_a_signal_of_the_agent_type_whose_work_was_reviewed() {
    let w = world();
    w.with(
        "reviewed",
        "name: Reviewed\nsteps:\n- id: build\n  agent: builder\n- id: review\n  agent: planner\n  input: steps.build.output\n  output: { blocking: number, findings: text }\n",
    );
    let run = w.start_wf("reviewed");
    let (build, _) = w.last_start();
    w.end(&build, "done on branch x");
    let (review, _) = w.last_start();
    w.end_with(&review, json!({"blocking": 2, "findings": "The retry loop never stops"}));
    assert_eq!(w.run(&run.id).state, "passed");

    let signals = w.signals("builder");
    assert_eq!(signals.len(), 1);
    assert_eq!((signals[0].kind, signals[0].text.as_str(), signals[0].step.as_deref()), ("findings", "The retry loop never stops", Some("build")));
    assert_eq!(signals[0].context.as_deref(), Some("2 blocking, found by review"));
    // The reviewer found them; they say nothing about it
    assert!(w.signals("planner").is_empty());

    // A review with nothing blocking is no signal
    let run = w.start_wf("reviewed");
    let (build, _) = w.last_start();
    w.end(&build, "done");
    let (review, _) = w.last_start();
    w.end_with(&review, json!({"blocking": 0, "findings": "Fine"}));
    assert_eq!(w.run(&run.id).state, "passed");
    assert_eq!(w.signals("builder").len(), 1);
}

#[test]
fn a_persons_note_is_a_signal_of_who_it_was_for_and_a_rejection_counts_once() {
    let w = world();
    let run = w.start();
    let (plan, _) = w.last_start();
    // For everyone, while the planner works; then for the builder's step, and for an agent type
    w.engine.post_note(&run.id, "Luc", "Keep the public API as it is", None).unwrap();
    w.engine.post_note(&run.id, "Luc", "Use the existing retry helper", Some("build")).unwrap();
    w.engine.post_note(&run.id, "Luc", "Shorter plans please", Some("planner")).unwrap();
    w.end(&plan, "plan A");
    let gate = w.run(&run.id).approvals[0].id.clone();
    // The reason is posted on the board as well: one signal, the rejection
    w.engine.decide(&gate, false, Some("Too vague".into()), "Luc").unwrap();

    let planner = w.signals("planner");
    let texts: Vec<(&str, &str)> = planner.iter().map(|s| (s.kind, s.text.as_str())).collect();
    assert_eq!(planner.len(), 3, "{texts:?}");
    assert!(texts.contains(&("note", "Keep the public API as it is")) && texts.contains(&("note", "Shorter plans please")));
    assert!(texts.contains(&("rejection", "Too vague")));
    assert_eq!(planner.iter().find(|s| s.text == "Shorter plans please").unwrap().step, None);
    let builder = w.signals("builder");
    assert_eq!(builder.iter().map(|s| (s.kind, s.text.as_str(), s.step.as_deref())).collect::<Vec<_>>(), [("note", "Use the existing retry helper", Some("build"))]);
}

#[test]
fn signals_cover_the_latest_runs_of_shared_agent_types_only() {
    let w = world();
    // A workflow's own planner is another thing than the shared one
    w.with(
        "own",
        "name: Own\nagents:\n  planner:\n    model: m\n    ask: never\nsteps:\n- id: plan\n  agent: planner\n- id: approve\n  approval:\n    summary: steps.plan.output\n  onReject: plan\n",
    );
    let run = w.start_wf("own");
    let (plan, _) = w.last_start();
    w.end(&plan, "p");
    let gate = w.run(&run.id).approvals[0].id.clone();
    w.engine.decide(&gate, false, Some("own planner".into()), "Luc").unwrap();
    w.engine.cancel_run(&run.id, "Luc").unwrap();
    assert!(w.signals("planner").is_empty());

    // One rejection a run, on more runs than are read
    for n in 0..=RUNS_MAX {
        let run = w.start();
        let (plan, _) = w.last_start();
        w.end(&plan, "p");
        let gate = w.run(&run.id).approvals[0].id.clone();
        w.engine.decide(&gate, false, Some(format!("reason {n}")), "Luc").unwrap();
        w.engine.cancel_run(&run.id, "Luc").unwrap();
    }
    let signals = w.signals("planner");
    assert_eq!(signals.len(), RUNS_MAX);
    assert_eq!(signals[0].text, format!("reason {}", RUNS_MAX), "newest first");
    assert!(signals.iter().all(|s| s.text != "reason 0"), "the oldest run is no longer read");
}

#[test]
fn a_teams_rejection_is_its_leads_and_a_stop_rule_is_no_signal() {
    let w = world();
    w.with(
        "teamgate",
        "name: Team gate
steps:
- id: design
  team:
    members: [planner, builder]
    lead: planner
    writer: builder
    goal: Agree on the change
    maxTurns: 10
- id: approve
  approval:
    summary: steps.design.output
  onReject: design
",
    );
    let before = w.members().len();
    let run = w.start_wf("teamgate");
    let m = w.members().split_off(before);
    let lead = m.iter().find(|x| x.2.team.as_ref().unwrap().lead).unwrap().0.clone();
    let builder = m.iter().find(|x| !x.2.team.as_ref().unwrap().lead).unwrap().0.clone();

    // The builder reaches its turn limit: a question to a person, no judgement of its work
    w.host(json!({"type": "job.ended", "jobId": builder, "result": "error", "output": null, "costUsd": 0.3, "error": "error_max_turns"}));
    let limit = w.run(&run.id).approvals[0].id.clone();
    assert!(w.signals("builder").is_empty());
    w.engine.decide(&limit, true, None, "Luc").unwrap();

    // The members go on; this time the builder fails for good, which is a signal of its own
    let again = w.members().split_off(before + 2);
    let builder = again.iter().find(|x| !x.2.team.as_ref().unwrap().lead).unwrap().0.clone();
    w.host(json!({"type": "job.ended", "jobId": builder, "result": "error", "output": null, "costUsd": 0.1, "error": "boom"}));
    let failures = w.signals("builder");
    assert_eq!(failures.iter().map(|s| (s.kind, s.text.as_str(), s.step.as_deref())).collect::<Vec<_>>(), [("failure", "boom", Some("design"))]);
    assert!(w.signals("planner").is_empty());
    w.engine.cancel_run(&run.id, "Luc").unwrap();

    // A team that finishes, then a gate rejected: put down to the lead
    let before = w.members().len();
    let run = w.start_wf("teamgate");
    let m = w.members().split_off(before);
    let lead2 = m.iter().find(|x| x.2.team.as_ref().unwrap().lead).unwrap().0.clone();
    assert_ne!(lead, lead2);
    w.host(json!({"type": "team.finish", "requestId": "f1", "jobId": lead2, "summary": "The design"}));
    let gate = w.run(&run.id).approvals[0].id.clone();
    w.engine.decide(&gate, false, Some("No migration plan".into()), "Luc").unwrap();
    let planner = w.signals("planner");
    assert_eq!(planner.iter().map(|s| (s.kind, s.text.as_str(), s.step.as_deref())).collect::<Vec<_>>(), [("rejection", "No migration plan", Some("design"))]);
    assert_eq!(planner[0].context.as_deref(), Some("The design"));
}
