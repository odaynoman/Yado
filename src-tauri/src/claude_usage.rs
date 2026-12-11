//! Claude's own plan limits, asked of the installed `claude` command.
//!
//! `claude -p /usage` prints what the interactive `/usage` screen shows.
//! The command uses its own sign-in; this app never opens a credential file.
//! It costs no tokens. Anything unexpected in the output means "no numbers",
//! and the UI falls back to its local estimate.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager};

/// Folder the probe runs in, so its short-lived session can be told apart.
pub const PROBE_DIR: &str = "yado-usage-probe";

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub label: String,
    pub used_percent: f64,
    /// As Claude words it, e.g. "Dec 12 at 3am".
    pub resets: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// `ok`, `signedOut` or `unavailable`.
    pub status: &'static str,
    pub windows: Vec<Window>,
}

/// Reads lines like `Current session: 13% used · resets 3am (Europe/Paris)`.
fn parse(text: &str) -> Vec<Window> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if !line.starts_with("Current ") {
                return None;
            }
            let (label, rest) = line.split_once(':')?;
            let (percent, after) = rest.split_once("% used")?;
            let used_percent: f64 = percent.trim().parse().ok()?;
            let resets = after.split_once("resets ").map(|(_, when)| {
                // Drop the trailing time zone name.
                when.split(" (").next().unwrap_or(when).trim().to_string()
            });
            Some(Window {
                label: label.trim().to_string(),
                used_percent,
                resets,
            })
        })
        .collect()
}

fn ask(dir: PathBuf) -> Option<String> {
    std::fs::create_dir_all(&dir).ok()?;
    let args = ["-p", "/usage", "--no-session-persistence"];
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // Through cmd, because an npm install is `claude.cmd`.
        let mut c = Command::new("cmd");
        c.args(["/C", "claude"]).args(args);
        c.creation_flags(CREATE_NO_WINDOW);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = Command::new("claude");
        c.args(args);
        c
    };
    let mut child = command
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let started = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if started.elapsed() > Duration::from_secs(40) {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    Some(out)
}

#[tauri::command]
pub async fn claude_limits(app: AppHandle) -> Report {
    let unavailable = Report {
        status: "unavailable",
        windows: Vec::new(),
    };
    let Ok(data) = app.path().app_local_data_dir() else {
        return unavailable;
    };
    let output = tauri::async_runtime::spawn_blocking(move || ask(data.join(PROBE_DIR))).await;
    let Ok(Some(text)) = output else {
        return unavailable;
    };
    let windows = parse(&text);
    if !windows.is_empty() {
        Report {
            status: "ok",
            windows,
        }
    } else if text.contains("/login") {
        Report {
            status: "signedOut",
            windows,
        }
    } else {
        unavailable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_usage_lines_and_ignores_the_rest() {
        let text = "You are on a subscription\n\n\
            Current session: 13% used · resets Dec 11 at 11pm (Europe/Paris)\n\
            Current week (all models): 7.5% used · resets Dec 17 at 3am (Europe/Paris)\n\
            Current week (Opus): 0% used\n";
        let w = parse(text);
        assert_eq!(w.len(), 3);
        assert_eq!(w[0].label, "Current session");
        assert_eq!(w[0].used_percent, 13.0);
        assert_eq!(w[0].resets.as_deref(), Some("Dec 11 at 11pm"));
        assert_eq!(w[1].used_percent, 7.5);
        assert_eq!(w[2].resets, None);
        assert!(parse("Not logged in · Please run /login").is_empty());
    }
}
