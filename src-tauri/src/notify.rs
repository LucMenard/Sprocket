//! Windows notifications when a run starts waiting for someone, fails or passes, as Settings › Notifications
//! says. Fired from here, not the window, which may be hidden in the tray.

use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::engine::Engine;
use crate::settings::{Settings, Store};

/// What to say when a run's state becomes `state`, if the settings want it said.
pub fn message(settings: &Settings, state: &str, workflow: &str, number: i64) -> Option<(String, String)> {
    let run = format!("{workflow} #{number}");
    match state {
        "waiting" if settings.notify_waiting => Some(("A run needs you".into(), format!("{run} waits for your approval or an answer"))),
        "failed" if settings.notify_failed => Some(("A run failed".into(), run)),
        "passed" if settings.notify_passed => Some(("A run finished".into(), run)),
        _ => None,
    }
}

/// A run that asks one thing after another is told of once in this long
const QUIET: Duration = Duration::from_secs(60);

/// Whether Sprocket's window is up and in front: then what changes is seen there, with no notification.
fn in_front(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false))
}

/// Looks at the runs' states each time the engine says something changed, and tells of the changes. Runs as they
/// are when it starts are only noted.
pub fn watch(app: AppHandle, engine: Arc<Engine>, settings: Arc<Store>, changed: Receiver<()>) {
    std::thread::spawn(move || {
        let states = || -> HashMap<String, (String, String, i64)> {
            engine.run_states().unwrap_or_default().into_iter().map(|(id, state, name, number)| (id, (state, name, number))).collect()
        };
        let mut last = states();
        let mut told: HashMap<String, Instant> = HashMap::new();
        while changed.recv().is_ok() {
            // Changes come in bursts: one look for all of them
            std::thread::sleep(std::time::Duration::from_millis(300));
            while changed.try_recv().is_ok() {}
            let now = states();
            let settings = settings.get();
            let seen = in_front(&app);
            told.retain(|_, at| at.elapsed() < QUIET);
            for (id, (state, name, number)) in &now {
                if last.get(id).map(|(s, ..)| s) == Some(state) || seen {
                    continue;
                }
                // Each tool ask makes the run wait again: once a minute is enough
                if state == "waiting" && told.contains_key(id) {
                    continue;
                }
                if state == "waiting" {
                    told.insert(id.clone(), Instant::now());
                }
                if let Some((title, body)) = message(&settings, state, name, *number) {
                    if let Err(e) = app.notification().builder().title(title).body(body).show() {
                        log::warn!("A notification couldn't be shown: {e}");
                    }
                }
            }
            last = now;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_only_what_the_settings_ask_for() {
        let defaults = Settings::default();
        assert!(message(&defaults, "waiting", "Fix a bug", 3).unwrap().1.contains("Fix a bug #3"));
        assert!(message(&defaults, "failed", "Fix a bug", 3).is_some());
        assert!(message(&defaults, "passed", "Fix a bug", 3).is_none());
        assert!(message(&defaults, "running", "Fix a bug", 3).is_none());
        let quiet = Settings { notify_waiting: false, notify_failed: false, notify_passed: true, ..Settings::default() };
        assert!(message(&quiet, "waiting", "w", 1).is_none());
        assert!(message(&quiet, "passed", "w", 1).is_some());
    }
}
