---
"sprocket": minor
---

Review steps can report **findings**: tick Reports findings on an agent step and its agent reports each problem it finds, with a severity, the file and line it is about and a suggested change. The step's panel lists them, two reviewers reporting the same problem make one finding, and PR Reviewer shows them on the pull request. A new example workflow, *Review a pull request*, runs the code and security reviewers side by side on a pull request and sums up with a new `summarizer` agent type.
