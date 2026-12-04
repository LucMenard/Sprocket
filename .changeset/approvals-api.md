---
"sprocket": minor
---

The local API lists every pending approval in one call (`GET /v1/approvals`) and can allow a tool ask for good: `scope: "always"` on an approval stores a rule for that agent step, listed and removable under `/v1/approval-rules`. A Bash rule is the command's first two words, never a chained command, and nothing is remembered on a pull request.
