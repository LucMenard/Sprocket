---
"sprocket": patch
---

Agents that only read stop asking for permission. On a pull request, and for agent types set to "Before writes", a shell command that only reads now runs without asking: `git diff`, `git log`, `git show`, `git status`, `grep`, `sed -n 20,45p`, `cat`, `head` and the like, also when chained with `&&`, `;` or `|`. A command that uses variables, `$(…)`, redirections or anything that could write is still asked about. Rebuild the agent host (`npm run host:build`) before `npm run tauri dev`.
