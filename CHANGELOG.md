# sprocket

## 0.4.0

### Minor Changes

- [#10](https://github.com/LucMenard/Sprocket/pull/10) [`2ec3c9e`](https://github.com/LucMenard/Sprocket/commit/2ec3c9e1388661169f59feacce74391b49211ded) Thanks [@LucMenard](https://github.com/LucMenard)! - "Review this agent type", in the Agents screen: one model call reads a shared agent type's file and what went wrong for it in its latest runs, and proposes at most two edits to its instructions. The proposal shows above the editor and under "Waiting on you", with the change line by line and the signals it rests on. You apply it, change it first, reject it with a note the next review reads, or dismiss it; nothing is applied otherwise.

- [#12](https://github.com/LucMenard/Sprocket/pull/12) [`f7a8e33`](https://github.com/LucMenard/Sprocket/commit/f7a8e33127daa7be525259dc7bfb5165d138565e) Thanks [@LucMenard](https://github.com/LucMenard)! - The Agents screen lists the proposals applied to an agent type. For each one, it shows what it changed and how the agent type's runs went before and after it: gates rejected, reviews with blocking findings and failed jobs, over the same number of runs. Restore puts back the instructions and description from before the latest applied proposal. It asks first if the agent type was edited since, and leaves the model, tools, MCP servers and ask policy as they are.

- [#10](https://github.com/LucMenard/Sprocket/pull/10) [`9b67863`](https://github.com/LucMenard/Sprocket/commit/9b67863c6cc6ee8f7062c1099d2411e290fff319) Thanks [@LucMenard](https://github.com/LucMenard)! - The Agents screen shows, beside a shared agent type, what went wrong for it in its latest runs: gates rejected with their reason, tool calls someone refused, failed steps, reviews with blocking findings on its work, and the notes people wrote on the board. A click opens the run, and an agent type with three or more shows the count in the list.

- [#10](https://github.com/LucMenard/Sprocket/pull/10) [`bb7fdc5`](https://github.com/LucMenard/Sprocket/commit/bb7fdc56a21e69880a3f9aae744620113897ee31) Thanks [@LucMenard](https://github.com/LucMenard)! - Three new example agent types: a test runner that diagnoses failures without editing, a design reviewer, and a code explorer. The builder and the planner examples now have full instructions, the builder, fixer and architect end with a handoff for the next step, and the planner and architect ask before they change anything in Jira or Confluence. New folders get these; an existing agents folder is left as it is.

- [#8](https://github.com/LucMenard/Sprocket/pull/8) [`385311f`](https://github.com/LucMenard/Sprocket/commit/385311fce7baa0bbe197b991497e1975b59b7320) Thanks [@LucMenard](https://github.com/LucMenard)! - Review steps can report **findings**: tick Reports findings on an agent step and its agent reports each problem it finds, with a severity, the file and line it is about and a suggested change. The step's panel lists them, two reviewers reporting the same problem make one finding, and Difflet shows them on the pull request. A new example workflow, *Review a pull request*, runs the code and security reviewers side by side on a pull request and sums up with a new `summarizer` agent type.

- [#14](https://github.com/LucMenard/Sprocket/pull/14) [`200234b`](https://github.com/LucMenard/Sprocket/commit/200234b9cd8e0a0613151096c8e75720a6b37ac4) Thanks [@LucMenard](https://github.com/LucMenard)! - A new example workflow, *Fix on a pull request*: Difflet's Fix starts it with a review finding or a reviewer's comment,
  and its agent changes the checkout's files for you to check and push from Difflet. A workflow that runs what you ask
  on pull requests is no longer listed in Tracket.

- [#13](https://github.com/LucMenard/Sprocket/pull/13) [`aac2224`](https://github.com/LucMenard/Sprocket/commit/aac22242d1ce2fc730ee4b6f2f285cc0e09a52f9) Thanks [@LucMenard](https://github.com/LucMenard)! - Run reviews on pull requests from GitHub Enterprise and GitLab (merge requests), not only github.com: a pull request
  can say its `host` and its `kind`. Runs on github.com pull requests are found and shown as before.

- [#7](https://github.com/LucMenard/Sprocket/pull/7) [`75e6b81`](https://github.com/LucMenard/Sprocket/commit/75e6b81263a76c7e68f97bc56a73c23ac6af612a) Thanks [@LucMenard](https://github.com/LucMenard)! - A workflow can be **offered on pull requests**: Difflet runs it on a checkout of a GitHub pull request instead of a Jira ticket, its steps read the pull request as `{{ pr.number }}`, `{{ pr.baseRef }}` and so on, and the run shows the pull request with Open on GitHub. Agents working on a pull request load only your user settings, never the settings, hooks or `CLAUDE.md` of the branch under review, and nothing but reading runs there without asking, whatever your allow rules or the agent type say. Agent types can list shell commands they run without asking (`allowBash`); the code and security reviewers now read git history and diffs without stopping to ask.

- [#9](https://github.com/LucMenard/Sprocket/pull/9) [`e9d0fc3`](https://github.com/LucMenard/Sprocket/commit/e9d0fc36b5d621fb5fdc1329a2230d95876d0b3e) Thanks [@LucMenard](https://github.com/LucMenard)! - Ask an agent a quick **question** about some code, outside any run, from the local API: it answers with reading tools only, you can ask follow-ups in the same session, and a question about a run's step forks that step's agent session so it can say why it did what it did. Difflet's Explain uses it.

- [#5](https://github.com/LucMenard/Sprocket/pull/5) [`3e6f4cb`](https://github.com/LucMenard/Sprocket/commit/3e6f4cbea46145ab74d6d9208db1758672da90ff) Thanks [@LucMenard](https://github.com/LucMenard)! - Sprocket has a **Settings** window, opened from the gear in the header, as in Tracket: the theme, updates, where your data is kept and what leaves your computer, and links to the project. Under **Updates**, **Check for updates** looks for a new version now and offers to install it, alongside the check Sprocket makes when it starts, which can be turned off there. The gear shows a dot while a new version waits to be installed. The theme is chosen there now, and its button left the header.

- [#5](https://github.com/LucMenard/Sprocket/pull/5) [`3e46650`](https://github.com/LucMenard/Sprocket/commit/3e46650bdf53e6a72fb86e1859a4dbbb4eb2a843) Thanks [@LucMenard](https://github.com/LucMenard)! - A new kind of step, **Switch**, takes one of several branches by a value, for example the kind of work an agent found: bug, feature, review. Each case is a branch named after the value it takes, compared without case. A default branch takes any other value; without one, a value with no case fails the step. Add it from the editor's palette, and name, add or remove its cases in the inspector.

- [#6](https://github.com/LucMenard/Sprocket/pull/6) [`152ccfe`](https://github.com/LucMenard/Sprocket/commit/152ccfe2f8c88b29de40f6d90635ff28ed1842ce) Thanks [@LucMenard](https://github.com/LucMenard)! - Talk with a step's agent from its panel. While it works, your message reaches it at its next turn. Once the step is over, its session picks up again to answer you, and the run doesn't wait for it.

- [#5](https://github.com/LucMenard/Sprocket/pull/5) [`501e1b8`](https://github.com/LucMenard/Sprocket/commit/501e1b8c508413458ec49b3a3f87c7ee54979bcd) Thanks [@LucMenard](https://github.com/LucMenard)! - Workflows have new **triggers**, set on their Start node in Workflows: a **schedule** (cron, with presets and the next times shown), **after another workflow** (when a run of it passes, fails or either), a **webhook** on the local API, and **Run now**. A run from a schedule, a webhook or Run now works in a repository folder with no Jira ticket; Start a run in Runs takes no ticket too. Each trigger shows its last run, or why its last try started nothing.

### Patch Changes

- [#5](https://github.com/LucMenard/Sprocket/pull/5) [`3aa2f40`](https://github.com/LucMenard/Sprocket/commit/3aa2f40616701e89f5fa7f64bbb699d6aca990b8) Thanks [@LucMenard](https://github.com/LucMenard)! - In the workflow editor, a condition, a switch and a loop have a dot for each way out (yes and no, each case and the default, the loop's body, and after it). Drag from one to link a node that way.

- [#6](https://github.com/LucMenard/Sprocket/pull/6) [`3ac9620`](https://github.com/LucMenard/Sprocket/commit/3ac96205feff2ceeb190bdac5dd029fe1c99d02c) Thanks [@LucMenard](https://github.com/LucMenard)! - The "Build a feature" example now ends by opening a pull request, linking it on the Jira ticket and moving the ticket to In Review, instead of posting a report.

- [#15](https://github.com/LucMenard/Sprocket/pull/15) [`77906b2`](https://github.com/LucMenard/Sprocket/commit/77906b25808cf25ab1f0136112846bcaa477bff3) Thanks [@LucMenard](https://github.com/LucMenard)! - Agents working on a pull request, and agents answering a question, no longer run any **git hook**. Git fires hooks even for commands that only read (`git status` and `git diff` fire `post-index-change`), and where your clone keeps its hooks in a folder of the repository (`core.hooksPath` set to `.husky` or `.hooks`), the script that ran was the one on the branch under review, unasked. Your own hooks stay off in those sessions too. Runs on a ticket's worktree keep the project's hooks, as before.

- [#14](https://github.com/LucMenard/Sprocket/pull/14) [`7906ff1`](https://github.com/LucMenard/Sprocket/commit/7906ff1780269ef5277c53ec13e65b54c8d223b1) Thanks [@LucMenard](https://github.com/LucMenard)! - The example `security-reviewer` agent can search the web again: its `WebSearch` tool had slipped into the list of
  shell commands it runs without asking, where it did nothing.

## 0.3.0

### Minor Changes

- [`7d57187`](https://github.com/LucMenard/Sprocket/commit/7d571870b2a7c96196296761affc02f3a3492284) Thanks [@LucMenard](https://github.com/LucMenard)! - New example agent types for development, review and design (fixer, test-writer, doc-writer, code-reviewer, security-reviewer, architect, ui-designer, researcher), and new example workflows: Build a feature, Review a change and Design a feature. Fix a bug now reviews its fix and fixes what blocks. A new agents or workflows folder gets them all; an existing one keeps what it has.

- [`e9f96e8`](https://github.com/LucMenard/Sprocket/commit/e9f96e8db532166aab114cbab8658d85172dc124) Thanks [@LucMenard](https://github.com/LucMenard)! - A new kind of step, **Launch a workflow**, runs another workflow and waits for it. You choose the workflow and what it is asked. Later steps read what its last step gave. The step fails if that run fails, and retrying it continues that run. Cancelling the outer run cancels it too.
  
  By default it runs on the same ticket, and Tracket shows the whole chain as one run. Give it a ticket (for example each subtask, in a loop) and it runs on that ticket instead, in that ticket's worktree, made the way Tracket's Start working makes it. When the launched workflow is at its limit of runs at once, the step waits for room instead of failing.

### Patch Changes

- [`5e5d620`](https://github.com/LucMenard/Sprocket/commit/5e5d6203e92732967fc4203121819f4d077f7e14) Thanks [@LucMenard](https://github.com/LucMenard)! - You can add MCP servers to an agent type again: the editor lists the servers your agents last loaded, and a server can be added by its name before any agent has used it.

## 0.2.0

### Minor Changes

- [`7fb3ead`](https://github.com/LucMenard/Sprocket/commit/7fb3ead4898314c7188f51a381b29e9c8eba936d) Thanks [@LucMenard](https://github.com/LucMenard)! - Sprocket can be installed from its GitHub releases and updates itself: when a new version is out, a band under the header offers to install it and restart. The installer brings the agent host with it; Claude Code must be installed on the computer.
