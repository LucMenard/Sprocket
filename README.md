# Sprocket

Runs Claude agent workflows on Jira tickets, beside [Tracket](../tracket). Tracket handles Jira; Sprocket runs
the agents. How it is built and why: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

Windows only for now.

## What works (0.1.0)

- **Runs.** A run takes a ticket through a workflow's steps:
  - An agent step starts an Agent SDK session in the ticket's worktree and goes on when it succeeds. Its result is
    available to later steps as `steps.<id>.output`, in text or as JSON fields when the step asks for them.
  - A condition takes its `yes` or its `no` branch from an expression such as
    `steps.triage.output.risky and steps.triage.output.severity == "high"`.
  - A switch takes one of several branches: the value of its expression (`switch: steps.triage.output.kind`)
    picks the case of that name (`cases: [{case: bug, steps: …}, …]`), compared as text without case, else its
    `default`. With no case for the value and no default, the step fails. The steps after it read whichever ran.
  - A script runs a command or a Bash (Git Bash) or Python script on this computer, in the run's folder:
    `script: {shell: bash, run: npm test, minutes: 10, env: {BRANCH: '{{ steps.plan.output.branch }}'}}`, with
    `input` on its stdin. Its text runs as written: values from the run reach it only through `env` and stdin, so a
    ticket or a request can't turn into commands. Later steps read `steps.<id>.output.exit_code`, `.stdout` and
    `.stderr` (the last 64 KB of each). A non-zero exit code doesn't fail the step; a condition after it decides.
    It fails only when it can't start or runs past its time limit (10 minutes unless set, 240 at most).
  - A For each takes every item of a list through its steps, one at a time or a few in parallel, and stops or goes
    on when an item fails.
  - Parallel branches run at the same time, and the step after them waits for all of them.
  - An action does one thing in another tool (a Jira comment or status change, a Slack message) through a small
    agent that has the MCP server for it.
  - A launch step (`launch: <workflow>`) runs another workflow on the same ticket and worktree, and waits for it.
    Its `input` becomes that run's request (`{{ request }}`), and what that run's last step gave becomes the
    step's output. The step fails if that run fails or is cancelled; retrying it continues that run. Cancelling
    the outer run cancels it too. A workflow can't launch one that is already running higher up the same chain,
    and Tracket shows the whole chain as the outer run. With `ticket` (`{{ subtask }}` in a loop, giving
    `SIS-301` or `SIS-301 Its title`), it runs on that ticket instead, in that ticket's worktree: the same one
    Tracket's Start working makes (`<repo>/.claude/worktrees/<KEY>`, on a branch named after the key, from origin's
    default branch), made when missing. That run then has its own row in Tracket. At the launched workflow's limit
    of runs at once, the step waits for room instead of failing.
  - **Triggers.** Besides Tracket, a workflow starts with Run now (its Start node in Workflows, or Start a run in
    Runs) and, by itself, from the `triggers` in its file:
    - `schedule: 0 9 * * 1-5` (five cron fields, this computer's time) with a `folder` and an optional `request`.
      Schedules run while Sprocket is open, in the tray too; a time missed while it was closed is skipped.
    - `after: <workflow>` (with `when: passed`, `failed` or `ended`): when a run of that workflow ends so, this one
      starts on its ticket and in its folder. Only runs started from outside count, and a chain that would come back
      to a workflow stops there.
    - `webhook: true` with a `folder`: a `POST /v1/workflows/<id>/start` on the local API, with the API token, starts
      it; the body `{"request": "…"}` is optional. The folder is always the trigger's, never the caller's.

    A run from a schedule, a webhook or Run now may have no Jira ticket: it works in the repository folder itself
    (not a worktree), Tracket doesn't list it, and a comment or status action on the ticket fails.
  - An approval step waits until someone approves it. Rejecting it can send the run back to an earlier step
    (`onReject`), with the reason passed to the agent.
  - An agent whose policy asks before a tool call waits for an answer. The answer goes back to the agent.
  - Closing or crashing the app marks running jobs **Interrupted**. Approval steps keep waiting. Retry resumes the
    agent's session where it stopped.
  - Each workflow has a limit on how many runs it can have at once, and a run keeps the workflow it started with.
  - A run has a **board**: notes its agents post for later steps (`post_note`) and read (`read_notes`), through
    tools the agent host serves itself. You read and post on it from Runs or from Tracket, and a rejection's reason
    lands there for the step that redoes the work. A workflow can turn its board off, and an agent type can be
    kept to reading it.
  - A **team step** puts several agent types on one step at the same time. They talk on the board
    (`post_note`, `read_notes`, `wait_for_note`); one of them (the writer) changes files, the others read and
    advise; the lead ends the step with `finish(summary)`, which becomes its output. Each member has stop rules
    (turns, dollars, minutes, under the workflow's team limits): reaching one stops the team and asks you whether
    it goes on. Runs shows the members, their sessions, and the board.
  - An agent can **ask a colleague**: `ask_agent(agentType, question)` runs a short session of that agent type in
    the same worktree, and its answer comes back to the agent. The workflow says who may be asked (the agent types
    its steps use, by default) and how many times a step may ask (3); an agent type can be kept from asking. The
    asked one can't ask in turn. Runs shows each step's asks, with the question, the answer and the session.
  - You can **talk with a step's agent** from its panel. While it works, your message reaches it at its next turn.
    Once the step is over, its session picks up again to answer you, as a chat beside the step: the run doesn't
    wait for it, and the step keeps its output.
- **Screens**, laid out like the mockup (canvas "Task & Agent Tracker", page V2) in Tracket's look:
  - Overview: counters, "Waiting on you" (approve, or reject with a reason), runs with their step dots, the agents
    at work and the recent events.
  - Runs: three resizable panes:
    - the run list, with filters;
    - the run's steps as a graph: the branch a condition took, a loop's items and how many are done, the arrow back
      to the step a rejection returns to;
    - the selected step's details: status, its loop items, attempts, approvals, output and JSON output, a
      timestamped log, Retry or Resume, and the agent session.

    Above them sit Cancel run, Open in Jira and Run again, and a run can be started by hand.
  - Workflows: an editor drawn like the canvas: a condition's `no` branch in a column on the right, a loop's steps
    in a dashed frame, parallel branches side by side. Drag the background to pan, scroll or use the buttons to
    zoom. Drag nodes to place them: the positions are kept in the workflow file (`layout:`), and Reset layout
    goes back to the automatic one. Drag a node's bottom dot onto another node to link them: it runs next, or
    alongside what already runs next (a parallel branch); an approval dragged onto an earlier step gets its
    rejection link. The inspector lists each node's links, deletes any of them, and links by keyboard. Deleting a
    link into a step leaves it and the steps after it "Not linked" until they are linked again. Any link can be
    deleted while editing; Save stays off until the graph is complete again, and hovering it lists what is
    missing. Click a link to select it. Keys: Delete or Backspace deletes the selected link or node, the arrows
    move the selected node (Shift: further), Escape leaves the link, Ctrl+Z and Ctrl+Y undo and redo, Ctrl+S saves. Deleting a workflow or an agent type,
    or leaving unsaved edits, asks first. Add agent steps, conditions, loops, approvals and actions, then set each one in the
    inspector: its name, agent type, input, instructions, JSON output fields, an expression, the items of a loop and
    how many at once, what an approval shows and where a rejection goes, what an action does. Steps can be moved and deleted, and you
    can edit the workflow's name, description and run limit. New, Save, Discard and Delete are there too. Save checks
    the workflow with the same rules as loading, and writes nothing when it fails.
  - Agents: an editor for the shared agent types: model, tools, MCP servers, when to ask a human, instructions and
    description. New and Delete are there too; an agent type still used by a workflow can't be deleted. Agent types
    still defined inside a workflow file are listed apart, with "Move to shared". Beside a shared agent type, "From
    its latest runs" lists what went wrong for it: gates rejected with their reason, tool calls someone refused,
    failed steps, reviews with blocking findings on its work, and the notes people wrote on the board. It reads the
    agent type's 20 latest runs, and a click opens the run. From three on, the list of agent types shows the count.
    "Review this agent type" has one model call read the agent type's file and those signals, and propose at most
    two edits to its instructions. The proposal shows above the editor and under "Waiting on you": why, the change
    line by line as the app worked it out, the signals it rests on, and what belongs elsewhere. You apply it,
    change it first, reject it with a note the next review reads, or dismiss it. Nothing is applied otherwise, and a
    proposal can't touch the model, the tools, the MCP servers or when the agent asks. "Applied proposals" lists
    what was applied, with the same counts over the same number of runs before and after each: gates rejected,
    reviews with blocking findings, failed jobs. Restore puts back the instructions and description from before the
    latest one, and asks first if the agent type was edited since.
  - Integrations: the Tracket connection (address, token, recent calls) and the MCP servers the agents see. Rules,
    status mapping and write-back to Jira are marked as coming later.
- **Window.** Borderless, with a tray icon. Closing the window keeps runs going in the tray. A second launch brings
  the running app to the front.
- **Local API for Tracket** on `http://127.0.0.1:47821`, with `Authorization: Bearer <token>` on every request. The
  token is in Windows Credential Manager, and Overview copies it.

  | Method and path | What it does |
  | --- | --- |
  | `GET /v1/health` | Version and the agent host's state |
  | `GET /v1/workflows?offered=true` | Workflows offered in Tracket (and those that run requests), with `forRequests` |
  | `GET /v1/workflows?for=pr` | Workflows offered on pull requests (LeafDiff) |
  | `GET /v1/tickets` | Each ticket's latest run in a few words: state, the oldest pending approval (id, kind, summary), the failed step, how many jobs work |
  | `GET /v1/runs?ticket=SIS-244` | Runs (of a ticket), newest first, with jobs, pending approvals and the board's notes |
  | `GET /v1/runs?pr=owner%2Fname%23412` | A pull request's runs, newest first, the same way |
  | `POST /v1/questions` | `{agentType, question, context?, folder?, pullRequest?, ticket?, fromJob?, askedBy?}`: a quick read-only question to an agent, outside any run; 201 with it, being answered. `fromJob` asks a run's agent job about its work, in a fork of its session and its run's folder |
  | `GET /v1/questions/{id}` | `{state, turns: [{question, answer}], costUsd, error, …}`; `answer` grows while the agent works |
  | `POST /v1/questions/{id}/follow-ups` | `{question}`: asked in the same session once the last answer is in |
  | `POST /v1/questions/{id}/cancel` | Stops the answer being written |
  | `GET /v1/runs/{id}/findings` | `{findings}`: what the run's reviewing steps reported. Lists of runs carry only `findingCount` |
  | `POST /v1/runs/{id}/notes` | `{body, to?, by}`: a person's note on the run's board; 201 with the note |
  | `POST /v1/runs` | `{workflow, ticket: {key, title, url}, folder, startedBy, request?}`; 201 with the run, 409 at the workflow's limit. A workflow with `forRequests` needs `request`, which its steps read as `{{ request }}`. `folder` must be the top of a git working tree on this computer (it is resolved, and kept resolved). Instead of `ticket`, `pullRequest: {repo, number, title, url, headSha, baseRef}` runs a workflow offered for pull requests on a checkout of one (see below) |
  | `POST /v1/runs/{id}/show` | Brings Sprocket's window up on the run |
  | `POST /v1/approvals/{id}` | `{decision: "approve" or "reject", reason?, by?, scope?: "once" or "always", undoSeconds?: 1 to 30}`; 409 if already decided. With `undoSeconds` the decision is held that long (shown as `held` on the approval) and applied afterwards unless undone. `always` on an approved tool ask remembers it as a rule for that agent step (a Bash command by its first two words, never a chained one); on a pull request nothing is remembered. Answers `{ok, rule}` |
  | `POST /v1/approvals/{id}/undo?by=` | Takes back a decision still held; 409 once applied |
  | `GET /v1/approvals` | Every pending approval of every run, oldest first, with its run, workflow, step and ticket or pull request |
  | `GET /v1/events` | Server-sent events: a `snapshot` (pending approvals, every run's state), then `approval.created`, `approval.changed`, `approval.decided`, `run.changed` and `job.said` (an agent's conversation has something new: ask for the transcript after your last `seq`; at most once a second per connection) as they happen. Needs the bearer header, so not a browser's EventSource |
  | `GET /v1/approval-rules`, `DELETE /v1/approval-rules/{id}` | The rules "always" remembered; delete one and it asks again |
  | `POST /v1/runs/{id}/cancel?by=` | Stops the agents and expires the approvals; closes a failed run |
  | `POST /v1/jobs/{id}/say` | `{text, by?}`: a message to a step's agent. While it works the agent reads it at its next turn; once the step is over it resumes the session as a chat of its own, without moving the run. 400 on a pull request's run (ask a question instead), 409 when the agent host is down or the step never started |
  | `GET /v1/jobs/{id}/transcript?after=` | The step's conversation, chats included: `{jobId, runId, lines: [{seq, at, role: agent, tool or you, text}], working: working, waiting or idle}`. `after` is the last `seq` the caller has |
  | `POST /v1/jobs/{id}/retry` | A failed or interrupted step again (resumes the session if there is one) |

- **Pull requests.** A workflow with `offerForPullRequests: true` (Offer it on pull requests, on its Start node) can
  run on a pull request instead of a ticket, on github.com, a GitHub Enterprise host or a GitLab (a merge request
  there): LeafDiff starts it on a checkout of the pull request's head,
  with the base branch fetched as `origin/<baseRef>`. Its steps read `{{ pr.repo }}`, `{{ pr.number }}`,
  `{{ pr.title }}`, `{{ pr.url }}`, `{{ pr.headSha }}` and `{{ pr.baseRef }}`. That checkout is someone else's code,
  so its agents load only your user settings: its `.claude/` settings, hooks and `CLAUDE.md` don't load. Your own
  allow rules don't skip the ask either: anything but reading goes to the agent type's policy, and an agent type set
  to *Never* asks like *Before writes*. A shell command is the exception, unless the agent type asks before
  every action: a command Sprocket can prove only reads runs at once, and any other is judged by Claude Code's auto
  mode from the rules of `permissions.yaml` in the data folder (`%APPDATA%\com.sprocket.app`). It runs, or it is
  refused and the agent is told why and goes on another way: a refused command is not put to you. The file holds sentences in plain words under `environment` (what the
  job is), `allow` (what runs) and `never` (what is refused): by default reading inside the checkout runs, and
  what changes anything, reads outside the checkout, reaches the network or runs the checkout's code is refused.
  Sprocket writes the file on the first such job, reads it again for each one, and doesn't start a job while it
  can't be read; delete it to get the defaults back. `url` must be the pull request's link on its host. A pull request elsewhere than github.com
  also gives its `host` (with its port, if any) and its `kind` (`github` or `gitlab`), and its runs are found with
  `?pr=<host>/<path>%23<number>`. Tracket doesn't list these
  runs.
- **Findings.** An agent step with `findings: true` (Reports findings, in the step's inspector) is a review: its
  agent gets a `report_finding` tool and reports each problem as it finds it, with a severity (high, medium, low), a
  title, the file and line it is about (or none, for the change as a whole), what goes wrong and a suggested change.
  The run keeps them, and the step's panel lists them. Two reviewers reporting the same title at the same place make
  one finding, with both finders and the most severe report's text. A step done again from scratch keeps only its new
  reports; one that resumes its session keeps what it had reported. A step reports at most 100. Findings come from an
  agent that read the code under review, so treat their text, and a suggested change above all, as untrusted: it is
  never applied by itself. The *Review a pull request* example runs the code and security reviewers side by side on a
  pull request, then a small `summarizer` sums the review up; copy it and `agents/summarizer.yaml` into an existing
  folder to get them.
- **Fixing on a pull request.** A workflow that is both offered on pull requests and runs what you ask is what
  LeafDiff's *Fix* starts, with a review finding or a reviewer's comment as the request. The
  [*Fix on a pull request*](workflows/fix-a-pull-request.yaml) example has its own `pr-fixer` change the checkout's files and
  nothing else (it reads with git unasked, and is told not to commit, push or run the code): LeafDiff shows the change and pushes it when its user says so. On a pull request every change to a file
  waits for your approval in Sprocket, as its code is someone else's, and a shell command that does more than read
  is refused by the rules of `permissions.yaml` (running the checkout's tests too, until you change them). Tracket doesn't list such a
  workflow. Copy the file into an existing folder to get it.
- **Questions.** A quick question to an agent type about some code, outside any run (LeafDiff's Explain): one
  session with reading tools only (Read, Grep, Glob), and only inside its folder, with no MCP server started, no
  board, and only your user settings (never the folder's settings, hooks or `CLAUDE.md`). Each turn stops at 30 agent
  turns, $2 or 10 minutes; four questions are answered at once. Follow-ups continue the same session. A question about
  a run's job forks that job's session, so the agent knows why it did what it did, and leaves the job's own session
  as it was.
- **Shell commands without asking.** An agent type's `allowBash` lists commands it runs without asking, whatever its
  policy: `git diff *` (a last `*` is any arguments). Only plain words match: a command with quotes, globs, `~`, `$`,
  joins, pipes or redirections, a path out of the folder (absolute, or with `..`), or an option that writes a file,
  runs a program or reads outside the folder (`--output`, `-O`, `--no-index`, `--contents`, external diff) never
  matches and is asked about as usual. The code and security reviewers allow `git diff`, `git log`, `git show` and `git blame`; an
  agents folder made before this keeps its files, so add the list to them by hand.
- **Workflows** are read from `%APPDATA%\com.sprocket.app\workflows\*.yaml`, and **agent types** from
  `%APPDATA%\com.sprocket.appgents\*.yaml`. A workflow's steps use the shared agent types. A workflow file may
  still define its own under `agents:`, and those win for that workflow. On first start the folders get
  [workflows/fix-a-bug.yaml](workflows/fix-a-bug.yaml), [workflows/ask-an-agent.yaml](workflows/ask-an-agent.yaml)
  (what Tracket's "Ask an agent" starts: copy it into an existing folder to get it) and [agents/](agents). The editors own these files: saving
  rewrites them, so comments written by hand are not kept.
- **Agent host** (`agent-host/`, Node + Claude Agent SDK). The app starts it, restarts it with a backoff if it dies,
  and kills it with its agents on quit. It also exits by itself if the app dies.
- **SQLite** at `%APPDATA%\com.sprocket.app\sprocket.sqlite`: runs, jobs, agent messages, approvals and
  the append-only activity log.
- **`permissions.yaml`** beside it: what a shell command may do in a job on a pull request (see above).

Next: the Tracket pull request (Settings › Sprocket, the Agents button and the Agents section on the ticket).
Later: notifications, the graph editor, Jira triggers.

## Development

Requirements:
- Node 22
- Rust 1.90 or later, with the MSVC toolchain
- The [Tauri prerequisites](https://tauri.app/start/prerequisites/)
- Claude Code installed and signed in (`claude --version`)

```bash
npm install
npm run host:install
npm run host:build          # agent-host/dist/host.cjs, which a debug build runs with node
npm run tauri dev           # the app with hot reload
npx tauri build --debug --no-bundle   # src-tauri/target/debug/sprocket.exe
```

Checks:

```bash
npx tsc -b && npm run lint && npm test
npm run typecheck --prefix agent-host
cargo test --manifest-path src-tauri/Cargo.toml
```

Environment variables:

| Variable | Effect |
| --- | --- |
| `SPROCKET_PORT` | Port of the local API (default 47821) |
| `SPROCKET_VIEW` | Debug builds only: the screen to open on (`runs`, `workflows`…) |
| `SPROCKET_DATA_DIR` | Debug builds only: another data folder (database, workflows, agent types), to try things apart from the real ones |
| `SPROCKET_REVIEW_MODEL` | The model that reviews an agent type (default `claude-opus-5-5`) |
| `SPROCKET_CLAUDE_PATH` | The `claude.exe` the agents use (default: `%USERPROFILE%\.local\bin\claude.exe`, then the `PATH`) |

A release build, as the pipeline makes it (the agent host as one exe beside the app, and the installer):

```bash
npm run release:build       # needs TAURI_SIGNING_PRIVATE_KEY set, for the update signature
```

### Release notes: changesets

The notes on the release page are written as the work happens, with [Changesets](https://github.com/changesets/changesets).
Every change to the app adds a changeset, a small file in `.changeset/` that says what changed in a sentence its users
would understand:

```bash
npm run changeset            # pick minor for a feature, patch for a fix, then describe it
npm run changeset -- --empty # for a change nobody will notice (docs, CI, refactor)
```

Commit the file with the change. A check on pull requests into `main` fails without one when the app's code changed;
commits pushed straight to `main` aren't checked.

### Releasing

Work lands on `main`; `release` is production. Pushing to `release` is what releases.

1. To release, fast-forward `release` to `main`:

   ```bash
   git push origin origin/main:refs/heads/release
   ```

2. The **Release** workflow does the rest. It gathers the changesets into `CHANGELOG.md` and raises the version in
   `package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`, commits that to `release` and opens a
   pull request from `release` into `main` (`main` only takes pull requests). **Merge that pull request with a merge
   commit**, not a squash, before the next release: it keeps the changesets from being gathered twice, and lets the
   next push to `release` fast-forward. If Actions may not open pull requests (Settings → Actions → General), the job
   fails with a link to open it by hand. Then it lints and tests, builds the agent host
   exe (`npm run host:sea`, with the workflow's Node 22 inside it) and the installer, signs the update, publishes
   `v<version>` with the changelog as its notes, and checks that the release has the installer, its signature and a
   valid `latest.json`.
3. Installed apps pick the update up from that `latest.json`: a band under the header offers to install it. Installing
   stops the agents first; runs that were going show as interrupted and can be retried.

A push to `release` with no changeset to gather releases nothing, since its version is already tagged. If the build
fails after the version commit, run the **Release** workflow again from the **Actions** tab, on the `release` branch.

Updates are signed with a key kept outside the repository. Make it once:

```bash
npx tauri signer generate -w ~/.tauri/sprocket.key
```

Put the public key (`~/.tauri/sprocket.key.pub`) in `src-tauri/tauri.conf.json` under `plugins.updater.pubkey`, and the
private key and its password in the repository secrets `TAURI_SIGNING_PRIVATE_KEY` and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. The workflow refuses to release without them. **Keep a backup of that key**:
apps already installed accept updates signed by it only, so losing it means everyone has to reinstall by hand.

## Third-party notices

The title bar, theme toggle, theme code, `src/index.css` and `src/components/ui/button.tsx` are adapted from
Tracket, MIT, Copyright (c) 2026 Hydhen.
