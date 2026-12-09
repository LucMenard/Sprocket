---
"sprocket": minor
---

A new kind of step, **Script**, runs a command or a Bash or Python script on this computer, in the run's folder. Values from the run reach it as environment variables or on stdin, never in its text. The steps after it read its exit code, its output and its errors (`steps.<id>.output.exit_code`, `.stdout`, `.stderr`), so a condition can branch on whether it succeeded. Add it from the editor's palette; a running script can be stopped, and a failed one retried.
