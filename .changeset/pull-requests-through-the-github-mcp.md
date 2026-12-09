---
"sprocket": minor
---

The builder opens pull requests with the GitHub MCP server instead of `gh`, which wasn't logged in and left a `pull/new` link where the pull request should be. It follows the `/scloud-open-pr` command: a clean tree is required, the PR is always a draft, the body is the project's template with a context paragraph, a solution of at most two sentences, `## Details` with a size note over 500 lines, unticked checklist items each with a `→` answer, and a `Co-Authored-By` line. Labels come only from those the repository already uses. The builder now lists the `github` and `Atlassian2` MCP servers, so its `gh` is refused.

Build a feature, Open a pull request and Fix a bug all open their PR this way, as a draft. Build a feature links the PR and moves the ticket to In Review only when a PR was opened. Fix a bug commits the fix, then a builder step opens the PR.
