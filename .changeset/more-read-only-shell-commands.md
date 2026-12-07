---
"sprocket": patch
---

More shell commands that only read run without asking: `cd` into a folder of the checkout, `find` (without `-exec`, `-delete` or an option that writes), `git -C <folder>`, more git reads (`ls-tree`, `cat-file`, `rev-list`, `describe`, `shortlog`, `grep` and others), `diff`, `stat`, `du`, `true`, quoted `$` anchors such as `"foo$"`, `{a,b}` lists, and grep patterns that start with `/`. Agents working in your own repositories may also read parent folders with `..`; pull request and question agents never do. Rebuild the agent host (`npm run host:build`) first.
