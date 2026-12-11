//! Everything that tells the user "something happened": preferences,
//! sounds, Windows toasts, the pill notice, and briefly raising the pill
//! above other windows. Also owns the focus-timer deadline, because a
//! webview hidden behind other windows may throttle its timers.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::sound::{self, Chime};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    pub sound_timer: bool,
    pub sound_agent: bool,
    pub sound_download: bool,
    /// Show the pill over other windows for a few seconds on an alert.
    pub peek: bool,
    /// Alert when a coding agent finishes.
    pub agent_alerts: bool,
    /// Cursor has no "finished" signal; this guesses from inactivity.
    pub cursor_alerts: bool,
    /// Agent turns shorter than this stay quiet.
    pub agent_min_secs: u64,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            sound_timer: true,
            sound_agent: true,
            sound_download: true,
            peek: true,
            agent_alerts: true,
            cursor_alerts: false,
            agent_min_secs: 20,
        }
    }
}

/// Alerts kept for the history list.
const HISTORY_LEN: usize = 30;

#[derive(Clone, Serialize, Deserialize)]
pub struct Past {
    kind: String,
    title: String,
    detail: String,
    /// Unix seconds.
    ts: u64,
}

static HISTORY: Mutex<Vec<Past>> = Mutex::new(Vec::new());
static HISTORY_PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn save_history(list: &[Past]) {
    if let (Some(path), Ok(json)) = (HISTORY_PATH.get(), serde_json::to_string(list)) {
        let _ = std::fs::write(path, json);
    }
}

fn remember(kind: &str, title: &str, detail: &str) {
    let Ok(mut list) = HISTORY.lock() else { return };
    list.insert(
        0,
        Past {
            kind: kind.into(),
            title: title.into(),
            detail: detail.into(),
            ts: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
        },
    );
    list.truncate(HISTORY_LEN);
    save_history(&list);
}

/// Newest first.
#[tauri::command]
pub fn alert_history() -> Vec<Past> {
    HISTORY.lock().map(|l| l.clone()).unwrap_or_default()
}

#[tauri::command]
pub fn alert_history_clear() {
    if let Ok(mut list) = HISTORY.lock() {
        list.clear();
        save_history(&list);
    }
}

pub struct PrefsState {
    path: PathBuf,
    value: Mutex<Prefs>,
}

impl PrefsState {
    pub fn load(data_dir: &std::path::Path) -> Self {
        let path = data_dir.join("prefs.json");
        let value = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let history = data_dir.join("alerts.json");
        if let (Some(saved), Ok(mut list)) = (
            std::fs::read_to_string(&history)
                .ok()
                .and_then(|t| serde_json::from_str::<Vec<Past>>(&t).ok()),
            HISTORY.lock(),
        ) {
            *list = saved;
        }
        let _ = HISTORY_PATH.set(history);
        Self {
            path,
            value: Mutex::new(value),
        }
    }
}

pub fn prefs(app: &AppHandle) -> Prefs {
    app.try_state::<PrefsState>()
        .and_then(|s| s.value.lock().ok().map(|p| p.clone()))
        .unwrap_or_default()
}

#[tauri::command]
pub fn get_prefs(state: State<'_, PrefsState>) -> Result<Prefs, String> {
    state
        .value
        .lock()
        .map(|p| p.clone())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_prefs(state: State<'_, PrefsState>, prefs: Prefs) -> Result<(), String> {
    let json = serde_json::to_string_pretty(&prefs).map_err(|e| e.to_string())?;
    std::fs::write(&state.path, json).map_err(|e| e.to_string())?;
    *state.value.lock().map_err(|e| e.to_string())? = prefs;
    Ok(())
}

#[tauri::command]
pub fn test_sound() {
    sound::play(Chime::AgentDone);
}

#[derive(Clone, Serialize)]
pub struct Notice {
    /// `timer`, `agentDone`, `agentWaiting` or `download`.
    pub kind: &'static str,
    pub title: String,
    pub detail: String,
}

pub fn announce(app: &AppHandle, kind: &'static str, title: String, detail: String) {
    let p = prefs(app);
    let (chime, audible, toast) = match kind {
        "timer" => (Chime::Timer, p.sound_timer, true),
        "agentDone" => (Chime::AgentDone, p.sound_agent, true),
        "agentWaiting" => (Chime::AgentWaiting, p.sound_agent, true),
        _ => (Chime::Download, p.sound_download, false),
    };
    eprintln!("[notify] {kind}: {title}");
    remember(kind, &title, &detail);
    if audible {
        sound::play(chime);
    }
    if toast {
        use tauri_plugin_notification::NotificationExt;
        // Windows only shows toasts for installed apps; the sound and
        // the pill notice cover the rest.
        if let Err(e) = app
            .notification()
            .builder()
            .title(&title)
            .body(&detail)
            .show()
        {
            eprintln!("[notify] toast not shown: {e}");
        }
    }
    let _ = app.emit(
        "notch://notice",
        Notice {
            kind,
            title,
            detail,
        },
    );
    if p.peek {
        peek(app, Duration::from_secs(6));
    }
}

/// Raises the compact pill above other windows for a while. Never over a
/// fullscreen app (video, games).
fn peek(app: &AppHandle, how_long: Duration) {
    #[cfg(windows)]
    {
        use crate::notch_daemon::{SharedHandle, Stage};
        use crate::windows::z_order;

        /// Newer peeks extend the stay; only the latest one lowers it.
        static GENERATION: AtomicU64 = AtomicU64::new(0);

        let compact = |app: &AppHandle| {
            app.try_state::<SharedHandle>()
                .and_then(|s| s.lock().ok().map(|s| s.stage == Stage::Compact))
                .unwrap_or(false)
        };
        let Some(win) = app.get_webview_window("main") else {
            return;
        };
        let Ok(hwnd) = win.hwnd() else {
            return;
        };
        let hwnd = hwnd.0 as isize;
        if !compact(app) || fullscreen_in_use() {
            eprintln!("[notify] peek skipped: open, hidden or a fullscreen app");
            return;
        }
        eprintln!("[notify] peek");

        let mine = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        z_order::set_topmost(hwnd, true);
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(how_long);
            if GENERATION.load(Ordering::SeqCst) != mine {
                return;
            }
            z_order::set_topmost(hwnd, false);
            if compact(&app) {
                z_order::set_z_order(hwnd, true);
            }
        });
    }
    #[cfg(not(windows))]
    let _ = (app, how_long, Ordering::SeqCst, AtomicU64::new(0));
}

/// Whether Windows says a video, game or presentation has the screen.
/// A window-size check is not enough: with an auto-hidden taskbar every
/// maximized window covers the whole screen.
#[cfg(windows)]
fn fullscreen_in_use() -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn SHQueryUserNotificationState(state: *mut i32) -> i32;
    }
    const BUSY: i32 = 2;
    const D3D_FULL_SCREEN: i32 = 3;
    const PRESENTATION_MODE: i32 = 4;
    let mut state = 0;
    let ok = unsafe { SHQueryUserNotificationState(&mut state) } == 0;
    ok && matches!(state, BUSY | D3D_FULL_SCREEN | PRESENTATION_MODE)
}

// ---------- focus timer deadline & stay awake ----------

struct Armed {
    deadline: SystemTime,
    kind: String,
    title: String,
}

static TIMER: Mutex<Option<Armed>> = Mutex::new(None);
static STAY_AWAKE: AtomicBool = AtomicBool::new(false);

/// Arms (or with `seconds: None` disarms) the countdown.
#[tauri::command]
pub fn timer_arm(kind: String, title: String, seconds: Option<u64>) {
    if let Ok(mut t) = TIMER.lock() {
        *t = seconds.map(|s| Armed {
            deadline: SystemTime::now() + Duration::from_secs(s),
            kind,
            title,
        });
    }
}

#[tauri::command]
pub fn set_stay_awake(on: bool) {
    STAY_AWAKE.store(on, Ordering::SeqCst);
}

fn apply_stay_awake(on: bool) {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn SetThreadExecutionState(flags: u32) -> u32;
        }
        const ES_CONTINUOUS: u32 = 0x8000_0000;
        const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
        const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
        let flags = if on {
            ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
        } else {
            ES_CONTINUOUS
        };
        unsafe { SetThreadExecutionState(flags) };
    }
    #[cfg(not(windows))]
    let _ = on;
}

pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || {
        // The execution state belongs to the thread that set it, so this
        // long-lived thread owns it.
        let mut awake = false;
        loop {
            std::thread::sleep(Duration::from_millis(250));

            let want = STAY_AWAKE.load(Ordering::SeqCst);
            if want != awake {
                apply_stay_awake(want);
                awake = want;
            }

            let due = TIMER.lock().ok().and_then(|mut t| {
                let expired = t.as_ref().is_some_and(|a| SystemTime::now() >= a.deadline);
                if expired {
                    t.take()
                } else {
                    None
                }
            });
            let Some(done) = due else { continue };
            let focus = done.kind == "focus";
            if focus {
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let state = app.state::<crate::db::Db>();
                if let Ok(conn) = state.0.lock() {
                    let _ = crate::db::insert(
                        &conn,
                        "Focus",
                        "focus_session",
                        Some(&done.title),
                        ts,
                    );
                };
            }
            let _ = app.emit("timer://done", &done.kind);
            let (title, detail) = if focus {
                let what = if done.title.is_empty() {
                    "Time for a break".to_string()
                } else {
                    done.title
                };
                ("Focus complete".to_string(), what)
            } else {
                ("Break over".to_string(), "Back to it".to_string())
            };
            announce(&app, "timer", title, detail);
        }
    });
}
