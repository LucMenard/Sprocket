# 0004: Tracket and LeafDiff talk to agents through what Sprocket already has

Date: 2026-12-04. Status: accepted; the three endpoints and the event are built.

## Context

The integration boards ("Tracket · Talk to the agents of the workflow", "Difflet · Talk about this") show two kinds of
conversation:

- On a ticket, Tracket lists the agents of the latest run. You pick one, read what it said and did, write to it, and
  see when it is working. "Open session in Sprocket" goes to the full transcript.
- On a review finding, LeafDiff's "Talk about this" asks the agent that reported it about that finding.

An earlier plan treated chat as missing from Sprocket. That was wrong. The engine already has both mechanisms; only
the local HTTP API does not expose them.

- **Talk** (`engine/talk.rs`). A message to a job's agent goes into its session while the step works and is read at
  its next turn. After the step has ended, the message resumes the session as a `chat` job of its own: the run does
  not wait for it and does not move because of it, and the step keeps its output. Sprocket's own screens use it
  through the Tauri commands `say_to_job` and `job_messages`.
- **Questions** (`engine/questions.rs`, `POST /v1/questions`). A read-only exchange with an agent outside any run,
  with follow-ups. With `fromJob` it continues a fork of a job's session, so the agent knows why it did what it did.
  Its tools are limited to Read, Grep and Glob. LeafDiff's Explain uses it, over HTTP.

What is missing for the Tracket board is access: nothing over HTTP lets an app send a message to a job, read its
transcript, or hear that something new was said.

## Decision

Add no conversation resource. Map the two intents to the two mechanisms that exist.

| Intent | Mechanism | Changes the work? |
| --- | --- | --- |
| Tracket "Talk to" an agent of a run | Talk, on the step's job | Yes: the agent may act, and its tool asks become approvals |
| LeafDiff "Talk about this" on a finding | Question with `fromJob` | No: read-only, on a fork |

### What Sprocket adds

1. `POST /v1/jobs/{id}/say` with `{text, by?}`. It calls `talk::say`. The id is the step's job; Sprocket finds the
   running session or the active chat itself. Errors keep their current meaning: 400 for an empty or over-long
   message or a step that is not an agent, 409 when the agent host is down or the session never started.
2. `GET /v1/jobs/{id}/transcript?after=<seq>`. The raw messages (`job_messages`) are the Agent SDK's own JSON, so each
   app would have to read them. This returns a small projection instead: `{seq, at, role, text}` with `role` one of
   `agent`, `tool` (one line, such as `Bash · git diff`) or `you`, plus `working` (`working`, `waiting` or `idle`) for the indicator. `after`
   returns only what is new. The chat jobs of an ended step are joined to its transcript, in order, so the app sees
   one conversation per agent.
3. A `job.said` event on the event stream (`events.rs`), carrying `{jobId, runId}` and no text. The app then asks
   for `transcript?after=` with the last `seq` it has. Agent messages come by the dozen, so the stream does not carry
   them and does not send one event per message: at most one per connection per second, with a last one after the
   second, and one more when the agent stops. Per connection, not per job, to keep the throttle to a single timer.
4. `by` on `say`, written to the activity log and shown on the message, as `by` already is on notes and decisions.

Tracket lists the agents from the run it already has: jobs of kind `agent` or `action` that are not superseded and
have a session (`hasSession`). Nothing new is needed for the list.

### What stays as it is

- Approvals. A chat's tool asks are ordinary approvals, listed with `stepId` `<step>~you`, so the requests list and
  the undo window apply to them without change.
- Questions. LeafDiff keeps using them. A finding's "Talk about this" must not use Talk: LeafDiff reviews other
  people's code, and a message there must not be able to change anything.

## Consequences

- Small surface: three endpoints and one event kind, no new tables, no new engine state. The projection is the only
  new logic and is a pure function of stored messages, so it is easy to test.
- Talk has no limits of its own. A chat resumes the step's agent type, so its turn, budget and time limits apply to
  each resumed session, not to the whole conversation. That is the current behaviour in Sprocket's screens and is kept.
- "Always allow" given inside a chat is stored for the step, not for the chat (the `~you` suffix is stripped), so it
  also applies to that agent's next runs in the workflow. The Tracket card must say so, as the Requests screen does.
- `talk::say` has no check for pull-request runs, so Sprocket's own screens can talk to a review agent today. Over
  HTTP, `say` is refused on a pull request's run (400). LeafDiff uses questions there, which keeps the rule that
  nothing but reading runs on a pull request without asking.
- The event for new messages is a hint, not a record. An app that misses one still gets everything by asking for the
  transcript after its last `seq`.

## Open questions

- Whether Tracket should show the chat for steps of a finished run at all. Talk allows it for a step's own agent; the
  board only shows it on a run that is going.

Settled while building:

- The agent host does echo a person's message into a live step's transcript (`Jobs.say` sends it back as a `job.message`
  marked `you`), so `say` stores nothing itself and the "you" line appears with the agent's next turn at the latest.
- A step waiting on a tool ask reports `waiting`, so the board can say "waiting for your decision" rather than "working".
