---
"sprocket": minor
---

Turn one trigger off without removing it: a switch on each schedule, "after another workflow" and webhook trigger, on Connect and in the workflow editor. A trigger that's off starts nothing (its webhook answers that it is off) and is kept in the workflow file as `off: true`. A schedule turned back on counts from then: the times it missed are skipped.
