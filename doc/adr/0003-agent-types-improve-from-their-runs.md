# 0003: Agent types improve from their runs, through proposals a person applies

Date: 2026-11-30. Status: accepted.

## Context

An agent type is a YAML file someone writes once and then edits by hand in the Agents screen. Runs record what went
wrong, and nothing brings it back to the instructions. A planner whose plan was rejected three times for the same
reason starts the fourth run with the same text.

What the core already stores, in SQLite:

- `approvals`: every gate with its decision and the reason of a rejection; every tool ask with the tool, its input,
  the decision and the reason.
- `jobs`: the attempt number, the state, the error, the cost and the output of each step, with its JSON fields
  (a review step's `blocking`).
- `notes`: the board, with the notes people posted.
- `messages`: the full transcript of each agent session.
- `runs.workflow_json`: the workflow as it was when the run started, with its agent types resolved. It says which
  agent type each step used, and with which instructions.

ClaudeQuest had this feature in two forms: the guild council for a team's definition, and "Review this playbook" for
a workflow. Both worked the same way. Evidence was collected during tasks, one model call with no tools proposed a
small change, the server computed the diff and the risk flags itself, and a person applied, edited or rejected it.
A rejection's note went to the next review. This ADR keeps that shape. ClaudeQuest's team files had no restore, and
its only sign that a change helped was a count of runs per version; both are addressed here.

What is particular to Sprocket:

- Agent types are local: they live in the data folder of one installation and belong to the person who runs them.
  The same file still serves every workflow and every repository that person works on.
- The app reads the files in its data folder. The editor owns them, checks a save with the same rules as loading and
  replaces the file in one step. The files have no history.
- Agents work unattended, with tools and MCP servers. A change to `tools`, `mcp`, `ask` or `model` changes what an
  agent may do and what it costs.
- The user's rule for Claude Code skills applies here too: at most two edits, each with evidence from real sessions,
  applied only with approval.

## Decision

A person starts a review of one agent type. The review ends in a proposal that the person applies, edits or rejects.
The app applies nothing by itself.

### 1. Evidence

The core collects the evidence for one agent type with queries, when the review starts. No agent spends a turn on it.
It covers the runs since the last proposal for that type was applied or dismissed, the 20 newest at most, and
40 signals at most. A signal is one of:

- a gate rejected with a reason, when its `onReject` step uses this agent type: the reason and the start of the
  summary that was rejected;
- a tool ask this agent type made that someone rejected: the tool, the start of its input, the reason;
- a job of this agent type that failed: the error and the attempt number. A job the app interrupted is none, nor a
  team member stopped by a stop rule, nor a retry by itself (a job sent back by a rejection has a second attempt too);
- a review of its work with `blocking` above 0: the findings, when the review step took its input from a step of
  this agent type;
- a note a person posted on the board for the agent type or for its step, or for everyone while one of its jobs ran
  (a note for everyone posted while the run waits at a gate is put down to nobody);
- the note of an earlier proposal for this type that was rejected.

A rejection or findings on a team step are put down to the team's lead.

Each signal carries the run's number, the step and the repository folder, so the card can link to the run.
Attribution reads `runs.workflow_json`, so a signal is tied to the instructions the agent had at that time.

### 2. The review call

A new kind of job in the agent host, `review`: one session with no tools, no MCP server and no settings sources
(so no `CLAUDE.md`), and a JSON output schema. Its model is `claude-opus-5-5`, or the one `SPROCKET_REVIEW_MODEL`
names.

The prompt holds the agent type's file, the signals, and one line on each other agent type. Signals written by agents
or copied from tickets sit between markers and are presented as observations to weigh. The call is told to treat
them as data.

The answer has:

- `title` and `rationale`;
- `edits`: at most two, each an exact find and replace in `instructions` (or text to append), with the ids of the
  signals it rests on;
- `description`: a new description, when the instructions changed what the agent type is for;
- `elsewhere`: lessons that belong somewhere else (a workflow step, another agent type, the agent type's tools or
  model), each with the reason.

The schema has no field for `model`, `ask`, `tools`, `mcp`, `board` or `colleagues`. A proposal cannot widen what an
agent may do. When the signals support no edit, the answer says so and the review ends with "Nothing to propose".

### 3. What the core checks

The core applies the edits to the instructions of the file the review read and computes the line diff. The model's
own account of the change is shown as the rationale only. The answer is refused, with the reason shown on the agent
type, when:

- an edit's text to find is absent from the instructions or present more than once;
- an edit cites no signal, or a signal that was not in the evidence;
- the result adds and removes more than 20 lines in all, is longer than 4,000 characters, or leaves no instructions;
- it changes nothing;
- the result fails the checks of a normal save.

One flag is shown on the card without refusing: "Removes a rule", when the change takes out more lines with
"never", "only", "don't", "do not" or "must" than it puts in.

An edit whose signals all come from one repository is a proposal like any other. This was first a refusal, then a
flag; both went when the agent types were settled as local (see below).

### 4. The proposal

A table `agent_proposals`: the agent type, the state (`reviewing`, `pending`, `empty`, `applied`, `rejected`,
`dismissed`, `failed`, `refused`), the file's text before and the instructions after, the edits, the rationale, the
signals, the note, who decided and when. `empty` is a review that proposed nothing: its reasons are shown, and it
can be dismissed. One review or pending proposal at a time for an agent type; a pending proposal whose agent type
changed under it gives way to a new review. A review with no answer after 10 minutes is `failed`.

A pending proposal shows under "Waiting on you" on the Overview and on its agent type in the Agents screen: the
rationale, the diff, the signals with a link to each run, and the `elsewhere` items. The actions:

- **Apply**: saves through the editor's save path. It is refused when the file changed since the review read it
  ("Review it again"). Jobs already running keep the instructions they started with.
- **Edit, then apply**: the person changes the text; the limits on size and on lines changed apply to it too.
- **Reject with a note**: the next review reads the note, and the signals stay open.
- **Dismiss**: closes it with no note and uses up its signals, so the same proposal doesn't come back. Applying
  uses them up too.

Each applied proposal keeps the text from before. **Restore** on the agent type writes its instructions and
description back through the same save path, and asks first when the file changed since. The model, tools, MCP
servers and ask policy stay as they are when it is restored: a restore never gives back a right someone took away
after the proposal. Only the latest proposal still applied can be restored, then the one before it. A restored
proposal keeps its signals used up.

### 5. When a review starts

On demand, with "Review this agent type" in the Agents screen. It needs at least one open signal. An agent type with
three or more open signals shows their count as a badge. No model call starts by itself.

### 6. Whether a change helped

The agent type shows, for each applied proposal, the same counts before and after it over the same number of runs:
runs, gates rejected, reviews with blocking findings, failed jobs. These are counts for the person to read; the app
draws no conclusion from them. "After" is the runs that had the applied instructions, until a restore, 20 at most;
"before" is as many runs just before it that had the instructions it replaced.

### Build order

1. **Signals** (no model; built 2026-11-30): the queries, and the list of open signals on an agent type. This shows
   whether attribution is right before any call is paid for. Until proposals exist, every signal of the 20 latest
   runs is open, and the notes of rejected proposals are not signals yet.
2. **The `review` job** (built 2026-11-30): the host's new kind of job and the protocol messages for it. The core
   side came with it, since a message nothing sends is dead code: the prompt, the answer's form, and the
   `agent_proposals` table with the states `reviewing`, `pending` and `failed`. Two commands start a review and
   list them; no screen calls them yet. Not in the prompt yet: the notes of rejected proposals. A late review is
   noticed when the next one starts. Only a review still going stops a new one; what a pending proposal does to
   the next review comes with the proposals.
3. **Proposals** (built 2026-12-01): the checks, the card, apply, edit, reject and dismiss, and "Review this agent
   type" in the Agents screen. A rejection's note now goes to the next review, and a late review is given up when the
   reviews are read, with no need to start another.
4. **Restore, and the counts before and after** (built 2026-12-01). Migration 15 keeps the file as applying left
   it, and who restored a proposal and when. No change to the host protocol.
5. Later: reviews of workflows (workflow files need versions first), and a proposal made with no model call when two
   runs were corrected the same way.

## Settled with the user

Settled on 2026-11-30.

- **Scope:** shared agent types only. Agent types written inside a workflow file get no review until they are moved
  to the shared ones.
- **Trigger:** on demand, with the badge. A review that starts by itself at a threshold, as ClaudeQuest did on a
  level-up, may come later.
- **Repository lessons** (changed on 2026-12-01): the agent types are local, so what their runs teach goes into
  their instructions, lessons from one repository included; the review is told to name the repository in such an
  edit. Agent types meant as a team's asset would be shared from a repository of their own, which this is not.
- **Where the card shows:** Sprocket only. Tracket can list proposals later through the HTTP API.
- **Limits:** two edits, 20 changed lines, 4,000 characters, 20 runs, 40 signals.
- **Restore** (settled on 2026-12-01): it puts back the instructions and the description only, and leaves the model,
  tools, MCP servers and ask policy as they are; only the latest proposal still applied can be restored, then the
  one before it; a restored proposal keeps its signals used up.

## Consequences

- The protocol between the core and the host gains the `review` job and its answer (protocol 10).
- A new table. `approvals` stays as it is: its `kind` allows `gate` and `tool` only, and a proposal is neither.
- Rejection reasons, tool inputs and review findings become the input of a model call. They can contain ticket text
  and code, which the agents of those runs already sent to the same model.
- The evidence is untrusted text. The limits above reduce what a planted instruction can do: no tools in the call,
  no field for rights, a diff computed by the core, a person on every apply. A proposal that reads well and is wrong
  remains possible, and the person is the check for it.
- A review costs one call on the review model, and only when someone asks for it.
- The live agent files move further from the examples in the repository. This is intended: the examples seed a new
  folder and a review never changes them.
