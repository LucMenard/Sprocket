---
"sprocket": minor
---

A workflow can be **offered on pull requests**: PR Reviewer runs it on a checkout of a GitHub pull request instead of a Jira ticket, its steps read the pull request as `{{ pr.number }}`, `{{ pr.baseRef }}` and so on, and the run shows the pull request with Open on GitHub. Agents working on a pull request load only your user settings, never the settings, hooks or `CLAUDE.md` of the branch under review, and nothing but reading runs there without asking, whatever your allow rules or the agent type say. Agent types can list shell commands they run without asking (`allowBash`); the code and security reviewers now read git history and diffs without stopping to ask.
