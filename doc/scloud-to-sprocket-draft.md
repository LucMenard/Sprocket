# Draft: ScloudGlobalClaudeSetup into Sprocket agents and workflows

Status: implemented as example files in `agents/` and `workflows/` (see "As built" at the end). Not yet registered in the Rust seed lists, and not copied into any data folder. Source: `C:\dev\ScloudGlobalClaudeSetup\.claude`
(8 subagents, 7 commands, 15 skills). The originals stay where they are; this only adds files to `agents/` and
`workflows/`.

## How I decided

Sprocket runs unattended. A step cannot ask a person a question mid-run: the only stops are an approval gate and a
tool ask. So:

- A role with a clear input and output becomes an **agent type**.
- A multi-stage orchestration becomes a **workflow**.
- Something interactive (it interviews you, groups your commits) stays a **command**.
- Pure discipline (verification, debugging) becomes **rules inside the instructions** of the agents that need it.
- Knowledge about the codebase (Pulumi, tests, pipelines conventions) stays a **skill** that the repo loads.

Sprocket instructions run 10 to 25 lines. The Scloud files run 100 to 375, mostly encyclopedic. Each conversion
keeps the Scloud-specific rules and drops the generic material.

## Mapping at a glance

| Scloud item | Becomes | Notes |
| --- | --- | --- |
| subagent `scloud-security-reviewer` | merge into existing `security-reviewer` | add Azure RBAC and Pulumi checks |
| subagent `scloud-code-reviewer` | dropped | `code-reviewer` already covers it |
| subagent `scloud-performance-reviewer` | **new agent** `performance-reviewer` | |
| subagent `scloud-patterns-reviewer` | **new agent** `patterns-reviewer` | |
| subagent `scloud-code-smell-reviewer` | **new agent** `code-smell-reviewer` | absorbs the silent-failure hunter |
| subagent `scloud-test-reviewer` | **new agent** `test-reviewer` | can run tests |
| subagent `scloud-coder` | merge into existing `builder` | file-scope rule and blocker report |
| subagent `scloud-fixer` | merge into existing `fixer` | fix report format |
| command `scloud-review` | **workflow** `review-a-change-full` | 6 reviewers in parallel |
| skill `scloud-cook` | **workflow** `cook-a-plan` | plan, code, 5 reviewers, fix rounds |
| command `scloud-local-pr-review` | **agent** `pr-reviewer` + **agent** `spec-checker`, used by `review-a-pull-request` | |
| skill `scloud-fix-pr-comments` | rules added to `pr-fixer` in `fix-a-pull-request` | |
| command `scloud-open-pr` | **agent** `pr-opener`, last step of build workflows | |
| skill `scloud-plan-review` | optional `scout` step in `build-a-feature` | 3 `code-explorer` branches |
| skill `scloud-ops-task` | **workflow** `run-an-ops-task` + **agent** `ops-runner` | approval gate before any prod action |
| skills `scloud-ops-troubleshooting`, `scloud-ops-command-recovery` | **agent** `ops-investigator` + workflow `investigate-infrastructure` | read-only |
| skill `scloud-systematic-debugging` | rules added to `fixer` | iron law, 3-strikes rule |
| skill `scloud-verification-before-completion` | rules added to `builder`, `fixer`, `pr-fixer` | |
| skills `plain-style`, `avoid-ai-writing` | rules added to `doc-writer`, `summarizer` | short version only |
| skill `scloud-requesting-code-review` | dropped | the review workflows replace it |
| skills `scloud-learnings`, command `scloud-refine` | dropped | Sprocket's signals and reviews do this (ADR 0003) |
| skills `scloud-pulumi`, `scloud-testing`, `scloud-azure-pipeline` | stay skills | see open question 2 |
| commands `scloud-commit`, `scloud-interview`, `scloud-new-ticket` | stay commands | interactive by design |

## New agent types

All new reviewers are read-only (`Read, Grep, Glob, Bash`), `ask: before-writes`, `claude-sonnet-5-5` like the
Scloud ones, and end with `{ critical, important, minor, findings }` so a workflow can branch on them.

- **performance-reviewer**: async anti-patterns, disposal, N+1, Azure SDK pagination, LINQ cost, Pulumi preview cost.
- **patterns-reviewer**: reads CLAUDE.md and the closest existing implementation first, then checks layering,
  naming, error and async conventions against it. No written convention, no finding.
- **code-smell-reviewer**: duplication, coupling, deep nesting, long methods, and swallowed exceptions.
- **test-reviewer**: coverage of new behaviour, assertions that can fail, edge cases. May run the test command
  (it asks first, `allowBash` stays empty).
- **spec-checker**: `claude-opus-5-5`, MCP `Atlassian2`. Reads the ticket and its comments, writes the acceptance
  checklist, then marks each item implemented (with `file:line`), missing, partial, or out of scope.
- **pr-reviewer**: `claude-opus-5-5`, `findings: true`. The 302-line protocol cut to about 40: spec first, then
  coherence; Tier 1 themes (stale leftovers, docs drift, written naming rules, NSG bands, boolean logic); the evidence
  gate (symbol definitions read, "unused" claims backed by a search result, a written convention cited); the tag
  prefixes and the short voice. It uses `ask_agent` to `code-explorer` for the recon the command did with parallel
  Explore agents. It never posts: LeafDiff posts findings.
- **pr-opener**: `claude-sonnet-5-5`. Refuses on a dirty tree or on main, names the branch from the ticket key,
  pushes, opens a **draft** PR from the project template, writes the body for the reviewer, applies labels.
- **ops-runner**: `claude-opus-5-5`, **`ask: every-action`**, `allowBash` empty. Triggers pipelines by REST, reads
  the pipeline YAML for parameters first, checks the real result from the timeline logs, never trusts `succeeded`.
- **ops-investigator**: read-only, `ask: before-writes`, no write tools. `az` queries, Log Analytics, meta storage,
  and the telemetry lookup for "which scloud command ran on this grid".

## Changes to existing agents

- `builder`: only edit inside the file scope named in the task; return a blocker (type, what is needed, partial
  progress) instead of guessing; list what you ran and its output.
- `fixer`: root cause before any change; after 3 failed fixes stop and question the design; fix report with fixed,
  partly fixed, not fixed, side effects.
- `pr-fixer` (in `fix-a-pull-request.yaml`): classify each comment. Fix `⚠️ issue`, `🥜 nitpick`, `🔤 typo`,
  `🗑️ chore`. For `🎯 suggestion` and `❓ question` change nothing and put a drafted reply in the handoff. Skip
  `🎫 new ticket`. Nobody can answer mid-run, so "ask the user" becomes "list it with a suggested reply".
- `security-reviewer`: add credential exposure in Pulumi config, Azure RBAC scope, and the false-positive list.
- `doc-writer`, `summarizer`: a 10-line subset of plain-style (no intensity words, no cleft emphasis, mark
  uncertainty where it sits, keyboard characters only).

## New workflows

### review-a-change-full (from `/scloud-review`)

```yaml
name: Review a change (full)
offerInTracket: true
steps:
- id: review
  branches:
  - [ { id: patterns, agent: patterns-reviewer, output: {critical: number, important: number, minor: number, findings: text} } ]
  - [ { id: smells, agent: code-smell-reviewer, output: ... } ]
  - [ { id: perf, agent: performance-reviewer, output: ... } ]
  - [ { id: security, agent: security-reviewer, output: ... } ]
  - [ { id: tests, agent: test-reviewer, output: ... } ]
  - [ { id: spec, agent: spec-checker, output: ... } ]
- id: report
  agent: summarizer     # per-agent sections, then the severity table and "ready to merge?"
- id: post
  agent: notifier
  action: { do: comment, text: "{{ steps.report.output }}" }
```

The existing `review-a-change` (code plus security) stays as the cheap version.

### cook-a-plan (from `scloud-cook`)

1. `parse`: `planner` reads the plan in the ticket, outputs `phases: list` of `{name, tasks[{text, files[]}]}`.
2. `approve`: gate on the parsed task structure (cook's "show the structure" step).
3. `code`: `forEach` over phases (sequential), inside it a `forEach` over tasks with `parallel: 2`, agent `builder`.
   Items share the worktree, so `parse` must only put tasks with disjoint files in the same phase.
4. `review`: branches of the 5 reviewers, each with the severity output.
5. `fix1`: if critical or important above 0, `fixer` with all findings. Then `review2` (same 5), then `fix2`
   only for critical, then a final `review3`. Anything left is listed in the report.
6. `report`: `summarizer`; nothing is committed (cook never commits).

### run-an-ops-task (from `scloud-ops-task`)

1. `plan`: `ops-runner` in plan-only mode reads the Ops ticket, resolves environment and targets, runs the
   in-scope and Az-credential checks, reads the pipeline YAML, and outputs `{environment, pipeline, parameters,
   targets, inScope, commands}`. If the environment is unclear it says so in the summary instead of guessing.
2. `approve`: gate. Summary is the exact pipeline, parameters, targets and in-scope status, plus the NOC reminder
   for in-scope grids. **Always required**, not only on prod. `onReject: plan`.
3. `run`: `ops-runner` triggers the run and polls it; every command is a tool ask.
4. `verify`: reads the timeline task logs; reports the real outcome.
5. No Jira comment and no status change (Safety Rule 4). The result stays in the run.

### investigate-infrastructure (from the two read-only ops skills)

Single step, `forRequests: true`, agent `ops-investigator`. Same shape as `ask-an-agent`.

## Changes to existing workflows

- `review-a-pull-request`: `code_review` uses `pr-reviewer`, plus a `spec_check` branch with `spec-checker`.
  Security review stays.
- `build-a-feature`, `fix-a-bug`: the `pr` step uses `pr-opener`. `build-a-feature` gets an optional `scout` step
  (3 `code-explorer` branches: architecture, conventions, similar implementations) followed by a revise step by
  `architect`, before the approval gate. Costs three extra agent runs per feature.

## Gaps in Sprocket that shape this draft

- No "repeat until no critical issues". Cook's unlimited fix loop becomes two fixed rounds.
- No reusable step groups, so the 5-reviewer block is repeated in each workflow that uses it.
- No mid-run questions: every "ask the user" in the Scloud files becomes a gate or a handoff note.
- No ticket-less workflow, so `scloud-new-ticket` and `scloud-interview` stay commands.

## Open questions for you

1. **Scloud rules in shared agents?** The reviewers lean on Scloud conventions (Pulumi three layers, NSG bands,
   Azure SDK). Pull-request jobs ignore the checkout's `.claude/`, so those rules must sit in the agent
   instructions to apply there. Put a short Scloud paragraph into each reviewer, or keep the agents generic?
2. **Convention skills.** `scloud-pulumi`, `scloud-testing`, `scloud-azure-pipeline` stay skills. Ticket worktrees
   load them; PR jobs do not. Fine, or fold a summary into `patterns-reviewer`?
3. **Ops reference files.** `scloud-ops-task` has 15 reference files (CloudPrem rollout, KV recreate, AA hotfix).
   They cannot fit in instructions. Copy them next to the agent files, or have `ops-runner` read them from
   `~/.claude/skills`?
4. **Names.** Keep the generic names above, or prefix everything `scloud-` to keep it apart from the stock agents?
5. **Scope.** All of it, or start with reviews and PR (the first four workflows) and leave ops for later?

## As built

Open questions, as answered by "everything":

1. Scloud rules sit in the reviewers' instructions (short paragraph each), so pull request jobs get them too.
2. The convention skills stay skills. `patterns-reviewer` carries a summary of the Pulumi rules.
3. The ops agents read the reference files in place, from `C:\dev\ScloudGlobalClaudeSetup\.claude\skills\...
eferences\`.
4. Generic names, no `scloud-` prefix. The live data folder already has an empty `pr-reviewer.yaml` stub: copying
   the new file over it replaces the stub.
5. All of it.

Differences from the draft:

- Added `ops-planner` (read-only, `before-writes`) so planning does not ask before every read. `ops-runner` keeps
  `every-action` and only runs the approved plan.
- `review-a-pull-request` gives `pr-reviewer` the right to ask `spec-checker` and `code-explorer` (`colleagues.canAsk`)
  instead of adding a third branch.
- `fix-a-bug` is unchanged: its fixer already opens the draft PR, so there is no `pr` step to replace.
- `cook-a-plan` takes tasks as a list of text lines (`phase | what | files`); a loop item cannot be an object.
  Tasks run one at a time (`parallel: 1`) since they share the worktree.
- Sprocket has `launch` and `switch` steps now. A later pass could replace the repeated reviewer blocks with a
  launched workflow; I kept them inline so the outputs can drive the conditions.
- Added changesets: `scloud-agents-and-workflows.md` and `more-read-only-shell-commands.md`.

## Consolidated to 12 agents (2026-12-07)

The specialist agents above were folded into fewer types, because a step's instructions can carry the focus:

- `planner` writes a plan, a design or a scout report (was `planner`, `architect`, `code-explorer`).
- `code-reviewer` reviews for bugs, or for one focus the step names: conventions, maintainability, performance, tests,
  the ticket (was `code-reviewer`, `patterns-reviewer`, `code-smell-reviewer`, `performance-reviewer`, `test-reviewer`,
  `spec-checker`).
- `builder` also opens the pull request from the project template (was `builder`, `pr-opener`).
- `ops-investigator` investigates and plans, read-only (was `ops-investigator`, `ops-planner`).
- Removed, unused by any workflow: `design-reviewer`, `test-writer`, `doc-writer`, `test-runner`.

The set is now: `planner`, `builder`, `fixer`, `code-reviewer`, `security-reviewer`, `pr-reviewer`, `summarizer`,
`notifier`, `ui-designer`, `researcher`, `ops-investigator`, `ops-runner`. The agent names in the sections above are
the ones from before this consolidation.

## Workflows after the pass (2026-12-07)

Eleven example workflows. "Cook a plan" was folded into "Build a feature" and "Review a change (full)" into
"Review a change".

| Workflow | Scope |
| --- | --- |
| Ask an agent | Does what you ask on a ticket: plan, your approval, build. No review, no PR. |
| Build a feature | Takes the plan on the ticket or designs, scouts the code, your approval, builds task by task, reviews, fixes what blocks, opens the PR, links it, moves the ticket. |
| Fix a bug | Plan, your approval, fix with a test, draft PR, one review, one re-fix. |
| Review a change | Four parallel reviews and one comment on the ticket. Changes nothing. |
| Design a feature | A team agrees on a design, you approve, it goes on the ticket. No code. |
| Open a pull request | Pushes the branch you committed and opens a draft PR from the template. Changes no file. |
| Refine a ticket | Acceptance criteria, effort and open questions, your approval, a comment. Creates no ticket. |
| Review a pull request | LeafDiff starts it. Tagged findings on the lines, and a summary. Posts nothing itself. |
| Fix on a pull request | LeafDiff starts it. Fixes one finding or comment in the checkout. Files only. |
| Run an ops task | Plan from the Ops ticket, your approval every time, run, verify from the logs. No Jira update. |
| Investigate infrastructure | Answers one infrastructure question, read-only. |
