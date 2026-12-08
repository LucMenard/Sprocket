---
"sprocket": patch
---

More shell commands that only read run without asking: `cd` into a folder of the checkout, `find` (without `-exec`, `-delete` or an option that writes), `git -C <folder>`, more git reads (`ls-tree`, `cat-file`, `rev-list`, `describe`, `shortlog`, `grep` and others), `diff`, `stat`, `du`, `true`, quoted `$` anchors such as `"foo$"`, `{a,b}` lists, and grep patterns that start with `/`. Agents working in your own repositories may also read parent folders with `..`; pull request and question agents never do. Rebuild the agent host (`npm run host:build`) first.

So do an absolute path inside the job's folder (`cd C:/work/pr-12/src && …`, also written `/c/work/pr-12/src`; one outside it still asks), `git check-ignore`, `sed -n` between two patterns (`sed -n '/^variable "a"/,/^}/p'`), a variable the command sets itself to one plain word (`f=src/a.cs; grep -n x $f`), and for git, find, sed and tail a glob that can only become paths under what it starts with (`git diff -- src/*/Handlers`). On a pull request, a `..` now reads when it stays inside the checkout from the folder the shell is in (`git -C ../../.. log` three folders down): the command is then run from that folder.

`gh` never runs unasked, and an agent type that lists the `github` MCP server is refused it. The review agents (`pr-reviewer`, `code-reviewer`, `security-reviewer`) now list the `github` MCP server and read a pull request's description, comments and reviews with it.
