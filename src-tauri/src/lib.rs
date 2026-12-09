mod agent;
mod api;
mod catalog;
mod commands;
mod db;
mod engine;
mod error;
mod events;
mod expr;
mod host;
mod notify;
mod settings;
mod token;
mod tray;
mod workflow;
mod worktree;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;

use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};

/// What every part of the core shares.
pub struct Ctx {
    pub host: Arc<host::Host>,
    pub engine: Arc<engine::Engine>,
    pub token: String,
    pub data_dir: PathBuf,
    pub workflows_dir: PathBuf,
    /// What the core acts on: closing the window, notifications, a run's budget, which apps the API answers
    pub settings: Arc<settings::Store>,
    /// To bring the window up on a run Tracket asks to see
    pub app: AppHandle,
    /// Told on every change to a run or an approval; the event stream wakes on it
    pub events: tokio::sync::broadcast::Sender<()>,
    /// Where the local API listens, or why it doesn't; None while it starts
    api: Mutex<Option<Result<String, String>>>,
    /// The latest calls to the local API, newest first, so Integrations can show Tracket is connected
    calls: Mutex<VecDeque<ApiCall>>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ApiCall {
    /// Milliseconds since 1970
    pub at: u64,
    pub method: String,
    pub path: String,
    pub status: u16,
}

const CALLS_KEPT: usize = 20;

/// The argument Windows starts Sprocket with when it starts with Windows
const IN_TRAY: &str = "--in-tray";

impl Ctx {
    pub fn api(&self) -> Option<Result<String, String>> {
        self.api.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_api(&self, state: Result<String, String>) {
        *self.api.lock().unwrap_or_else(|e| e.into_inner()) = Some(state);
    }

    pub fn record_call(&self, call: ApiCall) {
        let mut calls = self.calls.lock().unwrap_or_else(|e| e.into_inner());
        calls.push_front(call);
        calls.truncate(CALLS_KEPT);
    }

    pub fn calls(&self) -> Vec<ApiCall> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }
}

/// The engine's effects: jobs go to the agent host, and the UI and the notifications hear that runs changed.
struct LiveSink {
    host: Arc<host::Host>,
    app: AppHandle,
    events: tokio::sync::broadcast::Sender<()>,
    notify: std::sync::mpsc::Sender<()>,
}

impl engine::Sink for LiveSink {
    fn send(&self, message: host::protocol::CoreMessage) -> bool {
        self.host.send(message)
    }
    fn host_ready(&self) -> bool {
        self.host.is_ready()
    }
    fn changed(&self) {
        let _ = self.app.emit("runs-changed", ());
        let _ = self.notify.send(());
        // Nobody listening is no error
        let _ = self.events.send(());
    }
    fn said(&self) {
        let _ = self.events.send(());
    }
}

fn start(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = data_dir_from_env().unwrap_or(app.path().app_data_dir()?);
    std::fs::create_dir_all(&data_dir)?;
    let db = db::Db::open(&data_dir.join("sprocket.sqlite")).map_err(|e| e.message)?;
    db.activity(None, "app.started", Some(env!("CARGO_PKG_VERSION"))).map_err(|e| e.message)?;
    let token = token::load_or_create().map_err(|e| e.message)?;

    let host = host::Host::new();
    let workflows_dir = data_dir.join("workflows");
    let settings = Arc::new(settings::Store::load(&data_dir));
    let (events, _) = tokio::sync::broadcast::channel(16);
    let (notify, changed) = std::sync::mpsc::channel();
    let sink = LiveSink { host: host.clone(), app: app.handle().clone(), events: events.clone(), notify };
    let engine = Arc::new(engine::Engine::new(db, Box::new(sink), workflows_dir.clone()));
    engine.set_run_budget(settings.get().run_budget_usd);
    engine.run_scripts();
    // Nothing runs yet: whatever was running when the app last stopped is Interrupted
    engine.recover().map_err(|e| e.message)?;
    let handler = engine.clone();
    host.set_handler(Arc::new(move |event| handler.on_host(event)));

    let ctx = Arc::new(Ctx {
        host: host.clone(),
        engine,
        token,
        workflows_dir,
        data_dir,
        settings: settings.clone(),
        app: app.handle().clone(),
        events,
        api: Mutex::new(None),
        calls: Mutex::new(VecDeque::new()),
    });
    // Makes the folder with the example in it on first start
    let _ = workflow::load_all(&ctx.workflows_dir);
    app.manage(ctx.clone());

    schedule(ctx.engine.clone());
    apply_held_decisions(ctx.engine.clone());
    notify::watch(app.handle().clone(), ctx.engine.clone(), settings, changed);
    let data_dir = ctx.data_dir.clone();
    api::serve(ctx);
    let launch = host::find_claude()
        .ok_or_else(|| "Claude Code isn't installed: no claude.exe in ~/.local/bin or on the PATH".to_string())
        .and_then(|claude| {
            // A debug build runs the host from the repository; an installed one, the exe shipped beside it
            if cfg!(debug_assertions) {
                host::dev_launch(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".."), &claude, Some(&data_dir))
            } else {
                host::bundled_launch(&claude, Some(&data_dir))
            }
        });
    host.supervise(launch);

    tray::create(app)?;
    // Started with Windows: it waits in the tray, the window comes when asked for
    if std::env::args().any(|a| a == IN_TRAY) {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.hide();
        }
    }
    open_view_from_env(app);
    Ok(())
}

/// Applies a decision held for undo once its few seconds are up. It looks every second; most of the time nothing is
/// held and the look is one indexed query.
fn apply_held_decisions(engine: Arc<engine::Engine>) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.apply_due_decisions()));
    });
}

/// Looks at the workflows' schedules every 15 seconds, for as long as the app runs.
fn schedule(engine: Arc<engine::Engine>) {
    std::thread::spawn(move || loop {
        // A panic in one look mustn't end the schedules for the rest of the session
        let looked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.tick_schedules(chrono::Local::now())));
        match looked {
            Ok(Err(e)) => log::warn!("The schedules couldn't be looked at: {}", e.message),
            Err(_) => log::error!("Looking at the schedules panicked"),
            Ok(Ok(())) => {}
        }
        std::thread::sleep(std::time::Duration::from_secs(15));
    });
}

/// Debug builds only: `SPROCKET_VIEW=runs` opens on that screen, and `SPROCKET_THEME=light|dark` shows that
/// theme for this session (the saved choice is left alone), to check a screen without clicking.
#[cfg(debug_assertions)]
fn open_view_from_env(app: &tauri::App) {
    let word = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_lowercase()));
    let view = word("SPROCKET_VIEW");
    let theme = word("SPROCKET_THEME").filter(|t| t == "light" || t == "dark");
    if view.is_none() && theme.is_none() {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if let Some(view) = view {
                let _ = window.eval(format!("location.hash = '{view}'"));
            }
            if let Some(theme) = theme {
                let _ = window.eval(format!("document.documentElement.classList.toggle('dark', {})", theme == "dark"));
            }
        });
    }
}

#[cfg(not(debug_assertions))]
fn open_view_from_env(_: &tauri::App) {}

/// Debug builds only: `SPROCKET_DATA_DIR` keeps the database and the workflows somewhere else, to try
/// things without touching the real ones.
fn data_dir_from_env() -> Option<PathBuf> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var_os("SPROCKET_DATA_DIR").filter(|v| !v.is_empty()).map(PathBuf::from)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        // A second launch (from Tracket, or the Start menu) shows this one instead
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show_main(app)))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        // New versions from GitHub releases, checked against the public key in tauri.conf.json
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_notification::init())
        // Settings › General › Start with Windows: Windows keeps it, in the Run key, and starts it in the tray
        .plugin(tauri_plugin_autostart::Builder::new().arg(IN_TRAY).build())
        .plugin(tauri_plugin_log::Builder::default().level(log::LevelFilter::Info).build())
        .invoke_handler(tauri::generate_handler![
            commands::app_status,
            commands::list_workflows,
            commands::api_token,
            commands::open_data_dir,
            commands::list_runs,
            commands::run_findings,
            commands::start_run,
            commands::decide_approval,
            commands::cancel_run,
            commands::post_note,
            commands::retry_job,
            commands::stop_job,
            commands::set_trigger_on,
            commands::say_to_job,
            commands::job_messages,
            commands::activity,
            commands::mcp_servers,
            commands::api_calls,
            commands::open_workflow_file,
            commands::list_agents,
            commands::agent_signals,
            commands::review_agent,
            commands::agent_proposals,
            commands::apply_proposal,
            commands::reject_proposal,
            commands::dismiss_proposal,
            commands::restore_proposal,
            commands::agent_changes,
            commands::save_workflow,
            commands::create_workflow,
            commands::delete_workflow,
            commands::save_agent,
            commands::delete_agent,
            commands::share_agent,
            commands::stop_agents_for_update,
            commands::run_now,
            commands::trigger_statuses,
            commands::schedule_preview,
            commands::get_settings,
            commands::set_settings,
            commands::get_autostart,
            commands::set_autostart,
        ])
        .setup(|app| start(app))
        .on_window_event(|window, event| {
            // Closing the window keeps the app, and its runs, in the tray; or quits, when Settings says so
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                if app.try_state::<Arc<Ctx>>().is_none_or(|ctx| ctx.settings.get().keep_running) {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    app.exit(0);
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building the app");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            if let Some(ctx) = app.try_state::<Arc<Ctx>>() {
                ctx.host.shutdown();
            }
        }
    });
}
