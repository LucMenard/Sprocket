//! The settings the core acts on, kept in `<data dir>/settings.json`: closing the window, notifications, the
//! budget of a run, and which apps the local API answers. Starting with Windows isn't kept here: Windows has it
//! (the autostart plugin). The rest of the settings (theme, checking for updates) are the window's own.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, Result};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Closing the window hides it, and runs go on; off: closing it quits
    pub keep_running: bool,
    /// A Windows notification when a run starts waiting for someone
    pub notify_waiting: bool,
    pub notify_failed: bool,
    pub notify_passed: bool,
    /// The most one run may spend, in USD; none: no such limit
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_budget_usd: Option<f64>,
    /// Whether the local API answers Tracket, and LeafDiff (each says who it is in its User-Agent)
    pub allow_tracket: bool,
    pub allow_leaf_diff: bool,
}

impl Default for Settings {
    /// As Sprocket was before it had these settings, and as the design has them
    fn default() -> Self {
        Self {
            keep_running: true,
            notify_waiting: true,
            notify_failed: true,
            notify_passed: false,
            run_budget_usd: None,
            allow_tracket: true,
            allow_leaf_diff: true,
        }
    }
}

impl Settings {
    fn check(&self) -> Result<()> {
        if self.run_budget_usd.is_some_and(|b| b.is_nan() || b <= 0.0 || b > 10_000.0) {
            return Err(AppError::new("invalid", "The budget per run is more than $0 and at most $10,000"));
        }
        Ok(())
    }
}

/// The settings, as the file has them.
pub struct Store {
    path: PathBuf,
    current: RwLock<Settings>,
}

impl Store {
    /// A file that can't be read gives the defaults; it is written over at the next change.
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("settings.json");
        let current = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<Settings>(&text)
                .ok()
                .filter(|s| s.check().is_ok())
                .unwrap_or_else(|| {
                    log::warn!("{} can't be read: the defaults are used", path.display());
                    Settings::default()
                }),
            Err(_) => Settings::default(),
        };
        Self { path, current: RwLock::new(current) }
    }

    pub fn get(&self) -> Settings {
        self.current.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set(&self, settings: Settings) -> Result<Settings> {
        settings.check()?;
        let text = serde_json::to_string_pretty(&settings).map_err(|e| AppError::new("internal", e.to_string()))?;
        std::fs::write(&self.path, text)?;
        *self.current.write().unwrap_or_else(|e| e.into_inner()) = settings.clone();
        Ok(settings)
    }
}

/// Which app a call to the local API comes from, by its User-Agent, when the settings may refuse it.
pub fn refused(settings: &Settings, user_agent: &str) -> Option<&'static str> {
    if user_agent.starts_with("Tracket/") && !settings.allow_tracket {
        Some("Tracket")
    } else if (user_agent.starts_with("LeafDiff/") || user_agent.starts_with("Difflet/")) && !settings.allow_leaf_diff {
        Some("LeafDiff")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_keep_what_sprocket_did_and_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::load(dir.path());
        assert_eq!(store.get(), Settings::default());
        assert!(store.get().keep_running && store.get().run_budget_usd.is_none());

        let changed = Settings { run_budget_usd: Some(2.0), allow_leaf_diff: false, ..Settings::default() };
        store.set(changed.clone()).unwrap();
        assert_eq!(Store::load(dir.path()).get(), changed);
        assert_eq!(store.set(Settings { run_budget_usd: Some(0.0), ..Settings::default() }).unwrap_err().kind, "invalid");
        assert_eq!(store.get(), changed);

        // A file it can't read: the defaults
        std::fs::write(dir.path().join("settings.json"), "{ not json").unwrap();
        assert_eq!(Store::load(dir.path()).get(), Settings::default());
        // One from before a setting existed: that setting's default
        std::fs::write(dir.path().join("settings.json"), r#"{"notifyPassed":true}"#).unwrap();
        assert_eq!(Store::load(dir.path()).get(), Settings { notify_passed: true, ..Settings::default() });
    }

    #[test]
    fn each_app_can_be_refused_on_its_own() {
        let both = Settings::default();
        let no_leaf = Settings { allow_leaf_diff: false, ..Settings::default() };
        let no_tracket = Settings { allow_tracket: false, ..Settings::default() };
        assert_eq!(refused(&both, "LeafDiff/0.2.0"), None);
        assert_eq!(refused(&no_leaf, "LeafDiff/0.2.0"), Some("LeafDiff"));
        assert_eq!(refused(&no_leaf, "Difflet/0.1.0"), Some("LeafDiff"));
        assert_eq!(refused(&no_leaf, "Tracket/1.0.0"), None);
        assert_eq!(refused(&no_tracket, "Tracket/1.0.0"), Some("Tracket"));
        // A webhook call from anything else is never refused by these
        assert_eq!(refused(&Settings { allow_tracket: false, allow_leaf_diff: false, ..Settings::default() }, "curl/8.0"), None);
    }
}
