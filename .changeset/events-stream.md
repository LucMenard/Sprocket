---
"sprocket": minor
---

The local API streams what changes (`GET /v1/events`, server-sent events): a snapshot of the pending approvals and every run's state, then `approval.created`, `approval.decided` and `run.changed`. LeafDiff and Tracket can show requests as they arrive instead of polling.
