//! The optional link to Claude Code, off until switched on in Settings.
//!
//! It adds two entries to `~/.claude/settings.json`, both official:
//! - a status line, which Claude Code hands the plan limits it already has;
//! - a `PermissionRequest` hook, so a request can be answered from the notch.
//!
//! Claude Code runs this same program for both (see [`cli`]), and the two
//! sides talk through small files in the app's data folder: no port, no
//! token. The question also stays open in the terminal and the first answer
//! wins, so whenever anything here fails the hook just stays silent.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tauri::{AppHandle, Emitter};

use crate::agents::{home, now_ms, process_alive};

const HOOK_ARG: &str = "--claude-permission";
const STATUS_ARG: &str = "--claude-status";
const DISCONNECT_ARG: &str = "--claude-disconnect";
/// Claude Code stops the hook at this age; it gives up a little earlier.
const HOOK_TIMEOUT_SECS: u64 = 600;
/// Longer requests cannot be reviewed in the notch, so it won't allow them.
const MAX_DETAIL: usize = 20_000;
/// These need an answer with content, which only the session can take.
const SESSION_ONLY: [&str; 2] = ["AskUserQuestion", "ExitPlanMode"];

// ---------- shared files ----------

fn link_dir() -> PathBuf {
    // Dev builds can be pointed at a scratch folder for testing.
    #[cfg(debug_assertions)]
    if let Ok(p) = std::env::var("YADO_AGENTS_HOME") {
        return PathBuf::from(p).join("yado-link");
    }
    dirs::data_dir()
        .unwrap_or_default()
        .join("com.yado.notch")
        .join("claude-link")
}

fn settings_path() -> PathBuf {
    home().join(".claude/settings.json")
}

/// Readers never see a half-written file.
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Written by the hook, read by the notch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: String,
    /// The waiting hook process.
    pub hook_pid: u32,
    pub session_id: String,
    pub project: String,
    /// `Bash`, `Edit`, `mcp__…`
    pub tool: String,
    /// Exactly what would run or be written.
    pub detail: String,
    /// False when `detail` had to be cut: then it can only be denied here.
    pub complete: bool,
    /// Unix ms.
    pub since: i64,
}

// ---------- the side Claude Code runs ----------

/// Handles the command-line modes. True when this run was one of them and
/// the program should exit without opening a window.
pub fn cli() -> bool {
    match std::env::args().nth(1).as_deref() {
        Some(HOOK_ARG) => permission_hook(),
        Some(STATUS_ARG) => status_line(),
        Some(DISCONNECT_ARG) => {
            let _ = disconnect();
        }
        _ => return false,
    }
    true
}

fn stdin_text() -> String {
    let mut raw = Vec::new();
    let _ = std::io::stdin().take(16 * 1024 * 1024).read_to_end(&mut raw);
    String::from_utf8_lossy(&raw).into_owned()
}

/// Keeps the limits and passes the input on, for a status line that was
/// there before. On its own it prints nothing, so no line appears.
fn status_line() {
    let input = stdin_text();
    if std::env::args().nth(2).as_deref() == Some("--pass") {
        let _ = std::io::stdout().write_all(input.as_bytes());
    }
    let limits = serde_json::from_str::<Value>(input.trim_start_matches('\u{feff}'))
        .map(|v| v["rate_limits"].clone())
        .unwrap_or(Value::Null);
    // Absent until the first reply of a session: keep the last known ones.
    if limits.as_object().is_some_and(|l| !l.is_empty()) {
        let dir = link_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = write_whole(
            &dir.join("limits.json"),
            &json!({ "at": now_ms(), "limits": limits }).to_string(),
        );
    }
}

/// Characters that could hide or reorder text on screen are spelled out.
fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.replace("\r\n", "\n").chars() {
        let hidden = (c.is_control() && c != '\n' && c != '\t')
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
                | '\u{fe00}'..='\u{fe0f}' | '\u{e0000}'..='\u{e0fff}');
        if hidden {
            out.push_str(&format!("[U+{:04X}]", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// What the request would do, in full: the main part first, laid out to
/// read, then every other field it carries.
fn describe(tool: &str, input: &Value) -> String {
    let text = |k: &str| input[k].as_str();
    let main = match tool {
        "Bash" | "PowerShell" => text("command").map(|c| (c.to_string(), &["command"][..])),
        "Write" => text("file_path").zip(text("content")).map(|(path, content)| {
            (format!("{path}\n\n{content}"), &["file_path", "content"][..])
        }),
        "Edit" => text("file_path")
            .zip(text("old_string").zip(text("new_string")))
            .map(|(path, (old, new))| {
                (
                    format!("{path}\n\nReplace:\n{old}\n\nWith:\n{new}"),
                    &["file_path", "old_string", "new_string"][..],
                )
            }),
        _ => None,
    };
    let Some((mut out, shown)) = main else {
        return visible(&serde_json::to_string_pretty(input).unwrap_or_default());
    };
    let rest: Vec<String> = input
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| !shown.contains(&k.as_str()))
        .map(|(k, v)| format!("{k}: {}", v.as_str().map_or_else(|| v.to_string(), str::to_string)))
        .collect();
    if !rest.is_empty() {
        out = format!("{out}\n\n{}", rest.join("\n"));
    }
    visible(&out)
}

fn request_from(input: &Value, pid: u32, now: i64) -> Option<Request> {
    let tool = input["tool_name"].as_str()?.to_string();
    if SESSION_ONLY.contains(&tool.as_str()) {
        return None;
    }
    let detail = describe(&tool, &input["tool_input"]);
    let complete = detail.chars().count() <= MAX_DETAIL;
    Some(Request {
        id: format!("{now}-{pid}"),
        hook_pid: pid,
        session_id: input["session_id"].as_str().unwrap_or_default().to_string(),
        project: crate::agents::leaf(input["cwd"].as_str().unwrap_or_default()),
        tool,
        detail: detail.chars().take(MAX_DETAIL).collect(),
        complete,
        since: now,
    })
}

fn decision(allow: bool) -> Value {
    let decision = if allow {
        json!({ "behavior": "allow" })
    } else {
        json!({ "behavior": "deny", "message": "The user denied this from Yado Notch." })
    };
    json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": decision } })
}

fn notch_running(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("app.pid"))
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .is_some_and(process_alive)
}

/// `claude -p` in a script: it must not stall until someone looks at the
/// notch, so it keeps its own answer.
fn unattended() -> bool {
    // Lets a test drive the notch without a terminal.
    #[cfg(debug_assertions)]
    if std::env::var_os("YADO_LINK_UNATTENDED").is_some() {
        return false;
    }
    std::env::var("CLAUDE_CODE_ENTRYPOINT").is_ok_and(|e| e == "sdk-cli")
}

fn permission_hook() {
    if unattended() {
        return;
    }
    let dir = link_dir();
    let Ok(input) = serde_json::from_str::<Value>(&stdin_text()) else {
        return;
    };
    let Some(request) = request_from(&input, std::process::id(), now_ms()) else {
        return;
    };
    if let Some(allow) = ask(&dir, &request, Duration::from_secs(HOOK_TIMEOUT_SECS - 10)) {
        let _ = writeln!(std::io::stdout(), "{}", decision(allow));
    }
}

/// Posts the request and waits. `None` leaves the question to the session.
fn ask(dir: &Path, request: &Request, patience: Duration) -> Option<bool> {
    if !notch_running(dir) {
        return None;
    }
    let requests = dir.join("requests");
    let file = requests.join(format!("{}.json", request.id));
    let answer = requests.join(format!("{}.answer", request.id));
    std::fs::create_dir_all(&requests).ok()?;
    write_whole(&file, &serde_json::to_string(request).ok()?).ok()?;

    let start = Instant::now();
    let result = loop {
        std::thread::sleep(Duration::from_millis(120));
        match std::fs::read_to_string(&answer).as_deref() {
            Ok("allow") => break Some(true),
            Ok("deny") => break Some(false),
            _ => {}
        }
        // The notch removes a request that was settled in the session.
        if !file.exists() || start.elapsed() > patience || !notch_running(dir) {
            break None;
        }
    };
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(&answer);
    result
}

// ---------- limits for the rings ----------

/// `(label, used percent, resets at in unix seconds)`, and when it was seen.
pub type Limits = (i64, Vec<(&'static str, f64, Option<i64>)>);

fn parse_limits(text: &str) -> Option<Limits> {
    let v: Value = serde_json::from_str(text).ok()?;
    let found: Vec<_> = [("five_hour", "Session"), ("seven_day", "Week")]
        .into_iter()
        .filter_map(|(key, label)| {
            let w = &v["limits"][key];
            Some((label, w["used_percentage"].as_f64()?, w["resets_at"].as_i64()))
        })
        .collect();
    (!found.is_empty()).then_some((v["at"].as_i64()?, found))
}

pub fn limits() -> Option<Limits> {
    parse_limits(&std::fs::read_to_string(link_dir().join("limits.json")).ok()?)
}

// ---------- the notch side ----------

static OPEN: Mutex<Vec<Request>> = Mutex::new(Vec::new());

fn pending(dir: &Path, alive: impl Fn(u32) -> bool) -> Vec<Request> {
    let Ok(entries) = std::fs::read_dir(dir.join("requests")) else {
        return Vec::new();
    };
    let mut list: Vec<Request> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|path| {
            let r: Request = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
            if !alive(r.hook_pid) {
                let _ = std::fs::remove_file(&path);
                return None;
            }
            // Answered here; the hook is about to collect it.
            (!path.with_extension("answer").exists()).then_some(r)
        })
        .collect();
    list.sort_by_key(|r| r.since);
    list
}

pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || {
        let dir = link_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = write_whole(&dir.join("app.pid"), &std::process::id().to_string());
        loop {
            let list = pending(&dir, process_alive);
            let changed = OPEN.lock().is_ok_and(|mut open| {
                let changed = *open != list;
                *open = list.clone();
                changed
            });
            if changed {
                let _ = app.emit("agents://requests", &list);
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    });
}

/// Requests to withdraw: their session was waiting and no longer is, so the
/// question was answered there. A session never seen waiting proves nothing.
fn settled(
    open: &[Request],
    seen: &mut HashSet<String>,
    waiting: impl Fn(&str) -> Option<bool>,
) -> Vec<String> {
    seen.retain(|id| open.iter().any(|r| r.id == *id));
    let mut done = Vec::new();
    for r in open {
        match waiting(&r.session_id) {
            Some(true) => {
                seen.insert(r.id.clone());
            }
            Some(false) if seen.contains(&r.id) => done.push(r.id.clone()),
            _ => {}
        }
    }
    done
}

/// Takes down requests that were answered in the session. `waiting` gives a
/// session's state, or `None` if it is not known.
pub fn settle(waiting: impl Fn(&str) -> Option<bool>) {
    static SEEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    let Ok(mut seen) = SEEN.lock() else { return };
    let seen = seen.get_or_insert_with(HashSet::new);
    for id in settled(&agent_requests(), seen, waiting) {
        let _ = std::fs::remove_file(link_dir().join(format!("requests/{id}.json")));
    }
}

#[tauri::command]
pub fn agent_requests() -> Vec<Request> {
    OPEN.lock().map(|o| o.clone()).unwrap_or_default()
}

#[tauri::command]
pub fn answer_request(id: String, allow: bool) -> Result<(), String> {
    // Only a request on screen can be answered, and only if it was shown whole.
    let known = agent_requests()
        .into_iter()
        .find(|r| r.id == id)
        .ok_or("This request is no longer open")?;
    if allow && !known.complete {
        return Err("Too long to review here".into());
    }
    let path = link_dir().join(format!("requests/{}.answer", known.id));
    write_whole(&path, if allow { "allow" } else { "deny" }).map_err(|e| e.to_string())
}

// ---------- switching it on and off ----------

/// Whether a command in the settings is this program's.
fn ours(command: &Value, arg: &str) -> bool {
    command.as_str().is_some_and(|c| c.contains(arg))
}

fn our_hook(hook: &Value) -> bool {
    hook["args"][0] == HOOK_ARG
}

fn remove_from(settings: &mut Map<String, Value>, previous_line: Option<Value>) {
    if let Some(groups) = settings
        .get_mut("hooks")
        .and_then(|h| h.get_mut("PermissionRequest"))
        .and_then(Value::as_array_mut)
    {
        groups.retain_mut(|group| {
            let Some(hooks) = group["hooks"].as_array_mut() else {
                return true;
            };
            let before = hooks.len();
            hooks.retain(|h| !our_hook(h));
            hooks.len() == before || !hooks.is_empty()
        });
        if groups.is_empty() {
            if let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) {
                hooks.shift_remove("PermissionRequest");
                if hooks.is_empty() {
                    settings.shift_remove("hooks");
                }
            }
        }
    }
    if settings
        .get("statusLine")
        .is_some_and(|l| ours(&l["command"], STATUS_ARG))
    {
        match previous_line {
            Some(line) => settings.insert("statusLine".into(), line),
            None => settings.shift_remove("statusLine"),
        };
    }
}

/// Adds both entries. `status` is how a shell should call this program;
/// `can_wrap` says whether an existing status line can be piped through it.
fn add_to(
    settings: &mut Map<String, Value>,
    exe: &str,
    status: &str,
    can_wrap: bool,
) -> Result<(), String> {
    let hooks = settings
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("\"hooks\" in Claude's settings is not an object")?;
    hooks
        .entry("PermissionRequest")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or("\"PermissionRequest\" in Claude's settings is not a list")?
        .push(json!({
            "matcher": "*",
            "hooks": [{
                "type": "command",
                "command": exe,
                "args": [HOOK_ARG],
                "timeout": HOOK_TIMEOUT_SECS
            }]
        }));

    match settings.get_mut("statusLine") {
        None => {
            settings.insert(
                "statusLine".into(),
                json!({ "type": "command", "command": format!("{status} {STATUS_ARG}") }),
            );
        }
        // Theirs still draws the line; the input passes through us first.
        Some(line) if can_wrap => {
            if let Some(theirs) = line["command"].as_str().map(str::to_string) {
                line["command"] = format!("{status} {STATUS_ARG} --pass | {{ {theirs}\n}}").into();
            }
        }
        // Left alone: approvals work, limits need the desktop app.
        Some(_) => {}
    }
    Ok(())
}

/// The settings, or an error if the file is there but cannot be understood.
fn load(path: &Path) -> Result<Map<String, Value>, String> {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(e.to_string()),
        Ok(text) if text.trim().is_empty() => Ok(Map::new()),
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("Claude's settings.json has an error, so it was left alone: {e}")),
    }
}

fn save(path: &Path, settings: &Map<String, Value>) -> Result<(), String> {
    // Follow a link (dotfiles) instead of replacing it.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    write_whole(&path, &(text + "\n")).map_err(|e| e.to_string())
}

fn is_connected(settings: &Map<String, Value>) -> bool {
    settings
        .get("hooks")
        .and_then(|h| h["PermissionRequest"].as_array())
        .is_some_and(|groups| {
            groups
                .iter()
                .filter_map(|g| g["hooks"].as_array())
                .flatten()
                .any(our_hook)
        })
}

fn previous_line_path() -> PathBuf {
    link_dir().join("previous-status-line.json")
}

fn previous_line() -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(previous_line_path()).ok()?).ok()
}

#[cfg(windows)]
fn git_bash() -> bool {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    env("CLAUDE_CODE_GIT_BASH_PATH").is_some_and(|p| p.exists())
        || [
            env("ProgramFiles").map(|p| p.join("Git/bin/bash.exe")),
            env("LOCALAPPDATA").map(|p| p.join("Programs/Git/bin/bash.exe")),
        ]
        .into_iter()
        .flatten()
        .any(|p| p.exists())
}

#[cfg(not(windows))]
fn git_bash() -> bool {
    true
}

/// The program's path in a form both Git Bash and PowerShell run as typed:
/// no quotes, since PowerShell takes a quoted path for plain text.
fn shell_path(exe: &Path) -> String {
    let plain = exe.to_string_lossy().replace('\\', "/");
    if !plain.contains(' ') {
        return plain;
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        #[link(name = "kernel32")]
        extern "system" {
            fn GetShortPathNameW(long: *const u16, short: *mut u16, len: u32) -> u32;
        }
        let wide: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
        let mut buf = [0u16; 1024];
        let n = unsafe { GetShortPathNameW(wide.as_ptr(), buf.as_mut_ptr(), 1024) } as usize;
        if n > 0 && n < buf.len() {
            let short = std::ffi::OsString::from_wide(&buf[..n])
                .to_string_lossy()
                .replace('\\', "/");
            if !short.contains(' ') {
                return short;
            }
        }
        if !git_bash() {
            return format!("& '{plain}'");
        }
    }
    format!("'{plain}'")
}

fn connect() -> Result<(), String> {
    let path = settings_path();
    let mut settings = load(&path)?;
    let dir = link_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    // Start from the settings as they were without us.
    remove_from(&mut settings, previous_line());
    if path.exists() {
        std::fs::copy(&path, dir.join("claude-settings-backup.json")).map_err(|e| e.to_string())?;
    }
    match settings.get("statusLine") {
        Some(line) => write_whole(&previous_line_path(), &line.to_string())
            .map_err(|e| e.to_string())?,
        None => {
            let _ = std::fs::remove_file(previous_line_path());
        }
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    add_to(
        &mut settings,
        &exe.to_string_lossy(),
        &shell_path(&exe),
        git_bash(),
    )?;
    save(&path, &settings)
}

fn disconnect() -> Result<(), String> {
    let path = settings_path();
    let mut settings = load(&path)?;
    let before = settings.clone();
    remove_from(&mut settings, previous_line());
    if settings != before {
        save(&path, &settings)?;
    }
    let _ = std::fs::remove_file(previous_line_path());
    let _ = std::fs::remove_file(link_dir().join("limits.json"));
    Ok(())
}

#[derive(Serialize)]
pub struct LinkState {
    /// Claude Code has been used on this PC.
    available: bool,
    connected: bool,
}

#[tauri::command]
pub fn claude_link_state() -> LinkState {
    LinkState {
        available: home().join(".claude").is_dir(),
        connected: load(&settings_path()).is_ok_and(|s| is_connected(&s)),
    }
}

#[tauri::command]
pub fn claude_link_set(on: bool) -> Result<(), String> {
    if on {
        connect()
    } else {
        disconnect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn connecting_and_disconnecting_restores_the_settings() {
        let cases = [
            json!({}),
            json!({ "theme": "dark", "model": "opus" }),
            json!({ "statusLine": { "type": "command", "command": "~/line.sh", "padding": 2 } }),
            json!({ "zeta": 1, "hooks": {
                "Stop": [{ "hooks": [{ "type": "command", "command": "beep" }] }],
                "PermissionRequest": [{ "matcher": "Bash", "hooks": [{ "type": "command", "command": "log" }] }]
            }, "alpha": 2 }),
        ];
        for original in cases {
            let mut s = map(original.clone());
            let line = s.get("statusLine").cloned();
            add_to(&mut s, "C:/y.exe", "C:/y.exe", true).unwrap();
            assert!(is_connected(&s));
            assert!(ours(&s["statusLine"]["command"], STATUS_ARG));
            remove_from(&mut s, line);
            assert!(!is_connected(&s));
            // Compared as text, so the order of keys counts too.
            assert_eq!(Value::Object(s).to_string(), original.to_string());
        }
    }

    #[test]
    fn a_status_line_is_wrapped_only_when_the_shell_allows() {
        let original = json!({ "statusLine": { "type": "command", "command": "cd x && y # z" } });
        let mut s = map(original.clone());
        add_to(&mut s, "y", "y", false).unwrap();
        assert_eq!(s["statusLine"], original["statusLine"]);
        let mut s = map(original);
        add_to(&mut s, "y", "y", true).unwrap();
        assert_eq!(
            s["statusLine"]["command"],
            "y --claude-status --pass | { cd x && y # z\n}"
        );
    }

    #[test]
    fn unexpected_settings_are_refused() {
        assert!(add_to(&mut map(json!({ "hooks": [] })), "y", "y", true).is_err());
        let file = std::env::temp_dir().join(format!("yado-link-bad-{}.json", std::process::id()));
        std::fs::write(&file, "{ // comment\n}").unwrap();
        assert!(load(&file).is_err());
        std::fs::remove_file(&file).unwrap();
        assert!(load(&file).unwrap().is_empty());
    }

    #[test]
    fn requests_show_everything_or_say_so() {
        let ask = |tool: &str, input: Value| {
            request_from(&json!({ "tool_name": tool, "tool_input": input, "cwd": "D:\\work\\shop" }), 1, 2)
        };
        let r = ask("Bash", json!({ "command": "rm -rf x", "description": "Tidy up" })).unwrap();
        assert_eq!(
            (r.detail.as_str(), r.project.as_str(), r.complete),
            ("rm -rf x\n\ndescription: Tidy up", "shop", true)
        );
        let r = ask("Bash", json!({ "command": "ls", "dangerouslyDisableSandbox": true })).unwrap();
        assert_eq!(r.detail, "ls\n\ndangerouslyDisableSandbox: true");
        let r = ask("Edit", json!({
            "file_path": "a.ts", "old_string": "x", "new_string": "y", "replace_all": true
        }))
        .unwrap();
        assert_eq!(r.detail, "a.ts\n\nReplace:\nx\n\nWith:\ny\n\nreplace_all: true");
        // Text that would display in another order, or not at all.
        let r = ask("Bash", json!({ "command": "echo \u{202e}fr- mr\u{200b}\r\u{1b}[8m\n\tok" })).unwrap();
        assert_eq!(r.detail, "echo [U+202E]fr- mr[U+200B][U+000D][U+001B][8m\n\tok");
        let long = ask("Write", json!({ "file_path": "a", "content": "é".repeat(MAX_DETAIL) })).unwrap();
        assert!(!long.complete);
        assert!(ask("mcp__x__y", json!({ "to": "someone" })).unwrap().detail.contains("someone"));
        assert!(ask("AskUserQuestion", json!({})).is_none());
    }

    #[test]
    fn reads_the_limits_claude_code_reports() {
        let (at, l) = parse_limits(
            r#"{"at":5,"limits":{"five_hour":{"used_percentage":23.5,"resets_at":100},"seven_day":{"used_percentage":41}}}"#,
        )
        .unwrap();
        assert_eq!(at, 5);
        assert_eq!(l, [("Session", 23.5, Some(100)), ("Week", 41.0, None)]);
        assert!(parse_limits(r#"{"at":5,"limits":{"spend_limit":{}}}"#).is_none());
    }

    #[test]
    fn a_request_leaves_only_once_its_session_stops_waiting() {
        let mut r = request_from(&json!({ "tool_name": "Bash", "session_id": "s" }), 1, 2).unwrap();
        r.id = "a".into();
        let open = [r];
        let mut seen = HashSet::new();
        // Not reported as waiting yet, or not known at all: keep it.
        assert!(settled(&open, &mut seen, |_| Some(false)).is_empty());
        assert!(settled(&open, &mut seen, |_| None).is_empty());
        assert!(settled(&open, &mut seen, |_| Some(true)).is_empty());
        assert!(settled(&open, &mut seen, |_| None).is_empty());
        assert_eq!(settled(&open, &mut seen, |_| Some(false)), ["a"]);
        settled(&[], &mut seen, |_| None);
        assert!(seen.is_empty());
    }

    #[test]
    fn a_request_waits_for_its_answer() {
        let dir = std::env::temp_dir().join(format!("yado-link-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("requests")).unwrap();
        let me = std::process::id();
        let request = request_from(&json!({ "tool_name": "Bash", "tool_input": { "command": "ls" } }), me, 7).unwrap();
        let soon = Duration::from_secs(5);

        // No notch: the session is not kept waiting.
        assert_eq!(ask(&dir, &request, soon), None);

        std::fs::write(dir.join("app.pid"), me.to_string()).unwrap();
        let answer = |reply: Option<&'static str>| {
            let (dir, request) = (dir.clone(), request.clone());
            std::thread::spawn(move || {
                while pending(&dir, |_| true).is_empty() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                let file = dir.join(format!("requests/{}", request.id));
                match reply {
                    Some(r) => std::fs::write(file.with_extension("answer"), r).unwrap(),
                    None => std::fs::remove_file(file.with_extension("json")).unwrap(),
                }
            })
        };
        for (reply, expected) in [(Some("allow"), Some(true)), (Some("deny"), Some(false)), (None, None)] {
            let t = answer(reply);
            assert_eq!(ask(&dir, &request, soon), expected);
            t.join().unwrap();
            assert!(pending(&dir, |_| true).is_empty());
        }

        // A hook that died leaves nothing on screen.
        std::fs::write(
            dir.join("requests/7-1.json"),
            serde_json::to_string(&request).unwrap(),
        )
        .unwrap();
        assert!(pending(&dir, |_| false).is_empty());
        assert!(!dir.join("requests/7-1.json").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
