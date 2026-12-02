---
"sprocket": patch
---

Agents working on a pull request, and agents answering a question, no longer run any **git hook**. Git fires hooks even for commands that only read (`git status` and `git diff` fire `post-index-change`), and where your clone keeps its hooks in a folder of the repository (`core.hooksPath` set to `.husky` or `.hooks`), the script that ran was the one on the branch under review, unasked. Your own hooks stay off in those sessions too. Runs on a ticket's worktree keep the project's hooks, as before.
