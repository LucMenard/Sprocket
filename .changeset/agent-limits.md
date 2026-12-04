---
"sprocket": minor
---

An agent type can set when its sessions stop: max turns per run, budget per run and a run timeout (minutes of work, waiting for a person aside), each one optional, in its editor or under `limits:` in its file. Each agent step stops at the first one it reaches; in a team step, the lower of the team's limit and its agent type's applies. The agent host changes with it (protocol 11): run `npm run host:build` before `npm run tauri dev`.
