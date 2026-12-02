---
"sprocket": patch
---

The example `security-reviewer` agent can search the web again: its `WebSearch` tool had slipped into the list of
shell commands it runs without asking, where it did nothing.
