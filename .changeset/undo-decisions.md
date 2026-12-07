---
"sprocket": minor
---

A decision on an approval can be held for a few seconds so it can be undone: `undoSeconds` (1 to 30) on `POST /v1/approvals/{id}`, then `POST /v1/approvals/{id}/undo`. While it is held the approval stays pending and shows what was decided; the agent and the run are only told when the time is up. A new `approval.changed` event says when one is held or taken back.
