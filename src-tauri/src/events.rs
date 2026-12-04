//! The event stream (`GET /v1/events`): what changed in Sprocket, for an app that would otherwise poll.
//!
//! The engine only says "something changed". Each connection keeps the last picture it sent (the pending approvals
//! and the state of every run) and, on each change, sends the difference as typed events. A burst of changes that
//! is read late simply becomes one difference, so a slow reader never falls behind and never misses a state: it
//! sees the latest one.
//!
//! Events: `snapshot` (once, first: everything pending and every run's state), `approval.created`,
//! `approval.changed` (held for undo, or taken back), `approval.decided` (approved, rejected or expired), `run.changed` (a run started or its state changed),
//! `job.said` (an agent's conversation has something new: `{jobId, runId}`, no text; the app asks for
//! `GET /v1/jobs/{id}/transcript?after=`. It is a hint, so it is sent at most once a second, and once more when the
//! agent stops).

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{json, Value};

use crate::engine::PendingApproval;

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RunState {
    pub id: String,
    pub number: i64,
    pub workflow_id: String,
    pub state: String,
    pub ticket_key: String,
    pub pr_key: Option<String>,
}

#[derive(Default, Debug, Clone)]
pub struct Picture {
    pub approvals: BTreeMap<String, PendingApproval>,
    pub runs: BTreeMap<String, RunState>,
    /// For each agent working now (or in a chat): its run and how many messages it has
    pub said: BTreeMap<String, (String, i64)>,
}

impl Picture {
    pub fn new(approvals: Vec<PendingApproval>, runs: Vec<RunState>) -> Self {
        Self {
            approvals: approvals.into_iter().map(|a| (a.approval.id.clone(), a)).collect(),
            runs: runs.into_iter().map(|r| (r.id.clone(), r)).collect(),
            said: BTreeMap::new(),
        }
    }

    pub fn with_said(mut self, said: Vec<(String, String, i64)>) -> Self {
        self.said = said.into_iter().map(|(job, run, n)| (job, (run, n))).collect();
        self
    }

    /// The first thing a connection gets: everything as it is now.
    pub fn snapshot(&self) -> (&'static str, Value) {
        ("snapshot", json!({ "approvals": self.approvals.values().collect::<Vec<_>>(), "runs": self.runs.values().collect::<Vec<_>>() }))
    }
}

/// What happened between two pictures. `state_of` says how a gone approval ended (`approved`, `rejected`,
/// `expired`).
pub fn diff(before: &Picture, after: &Picture, state_of: impl Fn(&str) -> Option<String>) -> Vec<(&'static str, Value)> {
    let mut events = Vec::new();
    for (id, approval) in &after.approvals {
        if !before.approvals.contains_key(id) {
            events.push(("approval.created", json!(approval)));
        }
    }
    for (id, approval) in &after.approvals {
        // Held for undo, or taken back
        if before.approvals.get(id).is_some_and(|was| was != approval) {
            events.push(("approval.changed", json!(approval)));
        }
    }
    for (id, approval) in &before.approvals {
        if !after.approvals.contains_key(id) {
            let state = state_of(id).unwrap_or_else(|| "expired".into());
            events.push(("approval.decided", json!({ "id": id, "runId": approval.run_id, "state": state })));
        }
    }
    for (id, run) in &after.runs {
        if before.runs.get(id) != Some(run) {
            events.push(("run.changed", json!(run)));
        }
    }
    // More said since the last look, or an agent that stopped (what it said last has not been announced)
    for (job, (run, n)) in &after.said {
        if before.said.get(job).map(|(_, was)| was) != Some(n) {
            events.push(("job.said", json!({ "jobId": job, "runId": run })));
        }
    }
    for (job, (run, _)) in &before.said {
        if !after.said.contains_key(job) {
            events.push(("job.said", json!({ "jobId": job, "runId": run })));
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use crate::engine::PendingApproval;

    use super::*;

    fn approval(id: &str) -> PendingApproval {
        serde_json::from_value(json!({
            "id": id, "kind": "tool", "jobId": "j", "summary": "Bash", "toolName": "Bash", "input": null, "createdAt": "t",
            "runId": "r1", "runNumber": 1, "workflowId": "w", "workflowName": "W", "stepId": "plan", "ticketKey": "SIS-1",
            "prKey": null, "runState": "waiting", "held": null
        }))
        .unwrap()
    }

    fn run(id: &str, state: &str) -> RunState {
        RunState { id: id.into(), number: 1, workflow_id: "w".into(), state: state.into(), ticket_key: "SIS-1".into(), pr_key: None }
    }

    fn names(events: &[(&'static str, Value)]) -> Vec<&'static str> {
        events.iter().map(|(n, _)| *n).collect()
    }

    #[test]
    fn a_new_approval_and_a_run_that_waits_are_two_events() {
        let before = Picture::new(vec![], vec![run("r1", "running")]);
        let after = Picture::new(vec![approval("a1")], vec![run("r1", "waiting")]);
        let events = diff(&before, &after, |_| None);
        assert_eq!(names(&events), ["approval.created", "run.changed"]);
        assert_eq!(events[0].1["id"], "a1");
        assert_eq!(events[1].1["state"], "waiting");
    }

    #[test]
    fn a_gone_approval_says_how_it_ended() {
        let before = Picture::new(vec![approval("a1")], vec![run("r1", "waiting")]);
        let after = Picture::new(vec![], vec![run("r1", "waiting")]);
        let events = diff(&before, &after, |id| (id == "a1").then(|| "rejected".to_string()));
        assert_eq!(names(&events), ["approval.decided"]);
        assert_eq!(events[0].1, json!({"id": "a1", "runId": "r1", "state": "rejected"}));
        // Not found in the database any more: it expired with its run
        assert_eq!(diff(&before, &after, |_| None)[0].1["state"], "expired");
    }

    #[test]
    fn holding_a_decision_and_undoing_it_are_changes_of_the_same_approval() {
        let plain = approval("a1");
        let mut held = approval("a1");
        held.approval.held = Some(crate::engine::Held { decision: "approve".into(), by: "Luc".into(), until: "t".into() });
        let (a, b) = (Picture::new(vec![plain], vec![]), Picture::new(vec![held], vec![]));
        let held_events = diff(&a, &b, |_| None);
        assert_eq!(names(&held_events), ["approval.changed"]);
        assert_eq!(held_events[0].1["held"]["decision"], "approve");
        assert_eq!(names(&diff(&b, &a, |_| None)), ["approval.changed"]);
    }

    #[test]
    fn new_messages_and_an_agent_that_stopped_are_job_said_without_text() {
        let talking = |n| Picture::new(vec![], vec![]).with_said(vec![("j1".into(), "r1".into(), n)]);
        let events = diff(&talking(3), &talking(5), |_| None);
        assert_eq!(names(&events), ["job.said"]);
        assert_eq!(events[0].1, json!({"jobId": "j1", "runId": "r1"}));
        assert!(diff(&talking(5), &talking(5), |_| None).is_empty());
        // Gone from the picture: it ended, and its last words were not announced yet
        assert_eq!(names(&diff(&talking(5), &Picture::new(vec![], vec![]), |_| None)), ["job.said"]);
        // Starting to talk
        assert_eq!(names(&diff(&Picture::new(vec![], vec![]), &talking(1), |_| None)), ["job.said"]);
    }

    #[test]
    fn nothing_changed_nothing_is_sent() {
        let p = Picture::new(vec![approval("a1")], vec![run("r1", "waiting")]);
        assert!(diff(&p, &p.clone(), |_| None).is_empty());
    }

    #[test]
    fn a_burst_becomes_one_difference() {
        // Created and decided between two looks: the reader never needs to hear about it
        let before = Picture::new(vec![], vec![run("r1", "running")]);
        let after = Picture::new(vec![], vec![run("r1", "running")]);
        assert!(diff(&before, &after, |_| None).is_empty());
    }

    #[test]
    fn the_snapshot_carries_everything() {
        let (name, data) = Picture::new(vec![approval("a1")], vec![run("r1", "waiting")]).snapshot();
        assert_eq!(name, "snapshot");
        assert_eq!((data["approvals"].as_array().unwrap().len(), data["runs"].as_array().unwrap().len()), (1, 1));
    }
}
