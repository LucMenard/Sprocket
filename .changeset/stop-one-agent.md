---
"sprocket": minor
---

Stop one agent without cancelling its run: "Stop agent" in its session and in its step's panel. Its step shows as interrupted, neither its retries nor its "on failure" rule apply, and Resume picks its session up again. Other agents of the run keep working. The local API has it too: `POST /v1/jobs/{id}/stop`.
