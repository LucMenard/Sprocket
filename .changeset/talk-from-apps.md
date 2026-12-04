---
"sprocket": minor
---

An app can talk to a step's agent over the local API: `POST /v1/jobs/{id}/say` sends a message (refused on a pull request's run), and `GET /v1/jobs/{id}/transcript?after=` returns the conversation as numbered lines (what the agent said, one line per tool, what the person wrote) with whether the agent is working, waiting for a decision or idle. The event stream gets a `job.said` hint, at most once a second, to say when to ask again.
