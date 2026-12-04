---
"sprocket": minor
---

New settings. General: start with Windows (in the tray), and keep running when the window is closed (off: closing the window quits Sprocket). Notifications: a Windows notification when a run needs you, fails or finishes (the last is off by default; none while Sprocket's window is in front, and one a minute at most for a run that keeps asking). Agents: a budget per run; each agent then gets what the run has left at most, and a step that starts with nothing left fails saying so. Local API: allow Tracket and allow LeafDiff, each on its own; an app turned off is refused, and shows Sprocket as not answering, with the reason. They are kept in `settings.json` in the data folder.
