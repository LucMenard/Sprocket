---
"sprocket": minor
---

On a pull request, a shell command no longer waits for your approval (unless its agent type asks before every action). One Sprocket can prove only reads still runs at once. Any other (`git diff -- $(git diff --name-only | grep -v test)`, a loop, any variable) is judged by Claude Code's auto mode from rules written in plain words: it runs, or it is refused and the agent is told why and goes on another way, without the command being put to you. Tools that change files, and MCP tools that change something, still ask as the agent type says.

The rules are `permissions.yaml` in the data folder (`%APPDATA%\com.sprocket.app`), written on the first such job: sentences under `environment`, `allow` and `never`, with `{folder}` for the job's folder. By default reading inside the checkout runs; what changes a file or anything in git, reads outside the checkout, reaches the network or runs the checkout's code is refused. That includes its tests, which a fix on a pull request could run before once you approved the command: change the rules to allow it. Edit a sentence and the next job follows it; a job doesn't start while the file can't be read, and deleting it brings the defaults back.

This uses Claude Code's auto mode, which your Claude Code and your account must have.
