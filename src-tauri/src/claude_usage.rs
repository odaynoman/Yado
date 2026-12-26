//! Claude's plan limits, as the Claude desktop app last saw them.
//!
//! The desktop app is Chromium, so the reply behind its own Usage panel sits in
//! its HTTP cache on disk. This reads that one entry: no sign-in token, no
//! cookie, no network request. Every other cache file is looked at only as far
//! as the address it was saved under. When there is no entry the report says
//! so, and the UI shows no percentage rather than guess one.
//!
//! Claude Code reports its limits too, once linked (see [`crate::claude_link`]);
//! whichever figures are newer are shown.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub label: String,
    pub used_percent: f64,
    /// RFC 3339, as the reply words it.
    pub resets_at: Option<String>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// `ok` or `unavailable`.
    pub status: &'static str,
    pub windows: Vec<Window>,
    /// When these numbers were fetched, unix ms.
    pub as_of: u64,
    /// `app` or `code`: the desktop app or Claude Code.
    pub source: &'static str,
}

const MAGIC: [u8; 8] = 0xfcfb_6d1b_a772_5c30_u64.to_le_bytes();
/// Magic, version, key length, key hash and padding.
const HEADER: usize = 24;
const MAX_ENTRY: u64 = 512 * 1024;
const MAX_BODY: u64 = 1024 * 1024;
/// How far back, newest first, to look for the entry.
const MAX_EXAMINED: usize = 3000;

/// The entry found last time, so the folder is not searched again.
static LAST: Mutex<Option<PathBuf>> = Mutex::new(None);

/// True for `…/api/organizations/<id>/usage`, with or without a query.
fn is_usage_key(key: &str) -> bool {
    let Some((_, rest)) = key.split_once("claude.ai/api/organizations/") else {
        return false;
    };
    let path = rest.split('?').next().unwrap_or(rest);
    matches!(path.split_once('/'), Some((id, "usage")) if !id.is_empty())
}

/// The length of the address if this file holds the usage reply.
fn usage_key_len(path: &Path) -> Option<usize> {
    let mut head = [0u8; 512];
    let read = File::open(path).ok()?.read(&mut head).ok()?;
    if read < HEADER || head[..8] != MAGIC {
        return None;
    }
    let len = u32::from_le_bytes(head[12..16].try_into().ok()?) as usize;
    let key = head.get(HEADER..HEADER.checked_add(len)?)?;
    is_usage_key(std::str::from_utf8(key).ok()?).then_some(len)
}

/// The reply body: zstd as the server sends it, or plain JSON.
fn body(path: &Path, key_len: usize) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start((HEADER + key_len) as u64)).ok()?;
    let mut raw = Vec::new();
    file.take(MAX_ENTRY).read_to_end(&mut raw).ok()?;
    if raw.first() == Some(&b'{') {
        // Chromium writes its own trailer after the body.
        let end = raw.iter().rposition(|&b| b == b'}')? + 1;
        raw.truncate(end);
        return Some(raw);
    }
    let decoder = ruzstd::StreamingDecoder::new(raw.as_slice()).ok()?;
    let mut out = Vec::new();
    decoder.take(MAX_BODY).read_to_end(&mut out).ok()?;
    Some(out)
}

fn parse(json: &[u8]) -> Vec<Window> {
    let Some(value) = serde_json::Deserializer::from_slice(json)
        .into_iter::<serde_json::Value>()
        .next()
        .and_then(Result::ok)
    else {
        return Vec::new();
    };
    let Some(limits) = value["limits"].as_array() else {
        return Vec::new();
    };
    limits
        .iter()
        .filter_map(|limit| {
            let model = limit["scope"]["model"]["display_name"].as_str();
            let label = match (limit["kind"].as_str()?, model) {
                ("session", _) => "Session".to_string(),
                ("weekly_all", _) => "Week".to_string(),
                (_, Some(model)) => format!("Week ({model})"),
                (kind, None) => kind.replace('_', " "),
            };
            Some(Window {
                label,
                used_percent: limit["percent"].as_f64()?,
                resets_at: limit["resets_at"].as_str().map(str::to_string),
            })
        })
        .collect()
}

/// Cache folders of the desktop app, in its packaged and classic installs.
fn cache_dirs() -> Vec<PathBuf> {
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let subdirs = |dir: PathBuf| {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
    };
    let mut dirs = Vec::new();
    if let Some(local) = env("LOCALAPPDATA") {
        dirs.extend(subdirs(local.join("Claude-Data")).map(|p| p.join("Cache/Cache_Data")));
        dirs.extend(
            subdirs(local.join("Packages"))
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("Claude_"))
                })
                .map(|p| p.join("LocalCache/Roaming/Claude/Cache/Cache_Data")),
        );
    }
    if let Some(roaming) = env("APPDATA") {
        dirs.push(roaming.join("Claude/Cache/Cache_Data"));
    }
    if cfg!(target_os = "macos") {
        if let Some(home) = env("HOME") {
            dirs.push(home.join("Library/Application Support/Claude/Cache/Cache_Data"));
        }
    }
    dirs
}

fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().ok()?.modified().ok()
}

/// The limits in one cache file, if it is a usage reply that has any.
fn entry(path: &Path) -> Option<Vec<Window>> {
    let windows = parse(&body(path, usage_key_len(path)?)?);
    (!windows.is_empty()).then_some(windows)
}

/// The newest usage reply on disk that can be read. The app saves more than
/// one variant, and not every one carries the limits.
fn newest() -> Option<(PathBuf, Vec<Window>)> {
    let mut files: Vec<(SystemTime, PathBuf)> = cache_dirs()
        .into_iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flat_map(|entries| entries.flatten())
        .filter(|e| e.file_name().to_string_lossy().ends_with("_0"))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            (meta.len() <= MAX_ENTRY).then_some((meta.modified().ok()?, e.path()))
        })
        .collect();
    files.sort_unstable_by(|a, b| b.0.cmp(&a.0));

    // Only files newer than the entry already known can replace it.
    let known = LAST.lock().ok()?.clone();
    let known_at = known.as_deref().and_then(modified);
    let found = files
        .into_iter()
        .take(MAX_EXAMINED)
        .take_while(|(at, _)| known_at.is_none_or(|k| *at >= k))
        .find_map(|(_, path)| entry(&path).map(|w| (path, w)))
        .or_else(|| known.and_then(|p| entry(&p).map(|w| (p, w))));
    if let Some((path, _)) = &found {
        *LAST.lock().ok()? = Some(path.clone());
    }
    found
}

/// Unix seconds as RFC 3339, the way the desktop app's reply has them.
fn rfc3339(secs: i64) -> String {
    let days = secs.div_euclid(86_400) + 719_468;
    let (era, doe) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    let t = secs.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", t / 3600, t / 60 % 60, t % 60)
}

/// Newer figures from Claude Code replace the same windows from the app;
/// windows only the app knows, such as one model's, stay.
fn merge(app: Option<Report>, code: Option<crate::claude_link::Limits>) -> Option<Report> {
    let Some((at, limits)) = code else { return app };
    let at = u64::try_from(at).unwrap_or(0);
    if app.as_ref().is_some_and(|a| a.as_of >= at) {
        return app;
    }
    let mut windows: Vec<Window> = limits
        .into_iter()
        .map(|(label, used_percent, resets_at)| Window {
            label: label.to_string(),
            used_percent,
            resets_at: resets_at.map(rfc3339),
        })
        .collect();
    for w in app.into_iter().flat_map(|a| a.windows) {
        if windows.iter().all(|known| known.label != w.label) {
            windows.push(w);
        }
    }
    // The ring shows the first one: shortest window first.
    windows.sort_by_key(|w| match w.label.as_str() {
        "Session" => 0,
        "Week" => 1,
        _ => 2,
    });
    Some(Report {
        status: "ok",
        windows,
        as_of: at,
        source: "code",
    })
}

fn read() -> Option<Report> {
    merge(read_app(), crate::claude_link::limits())
}

fn read_app() -> Option<Report> {
    let (path, windows) = newest()?;
    let as_of = modified(&path)?.duration_since(UNIX_EPOCH).ok()?;
    Some(Report {
        status: "ok",
        windows,
        as_of: as_of.as_millis() as u64,
        source: "app",
    })
}

#[tauri::command]
pub async fn claude_limits() -> Report {
    tauri::async_runtime::spawn_blocking(read)
        .await
        .ok()
        .flatten()
        .unwrap_or(Report {
            status: "unavailable",
            windows: Vec::new(),
            as_of: 0,
            source: "app",
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_usage_address_is_accepted() {
        let base = "1/0/https://claude.ai/api/organizations/abc";
        assert!(is_usage_key(&format!("{base}/usage")));
        assert!(is_usage_key(&format!("{base}/usage?via=plan&pace=1")));
        assert!(!is_usage_key(&format!("{base}/usage/history")));
        assert!(!is_usage_key(&format!("{base}/chat_conversations")));
    }

    #[test]
    fn reads_the_limits_and_ignores_the_rest() {
        let json = br#"{"five_hour":null,"limits":[
            {"kind":"session","percent":41,"resets_at":"2026-12-12T17:50:00Z","scope":null},
            {"kind":"weekly_all","percent":37,"resets_at":null,"scope":null},
            {"kind":"weekly_scoped","percent":5,"scope":{"model":{"display_name":"Opus"}}}
        ]}trailer"#;
        let w = parse(json);
        assert_eq!(
            w.iter().map(|w| (w.label.as_str(), w.used_percent)).collect::<Vec<_>>(),
            [("Session", 41.0), ("Week", 37.0), ("Week (Opus)", 5.0)]
        );
        assert_eq!(w[0].resets_at.as_deref(), Some("2026-12-12T17:50:00Z"));
        assert!(parse(b"{}").is_empty());
    }

    #[test]
    fn newer_figures_win_and_model_windows_stay() {
        let app = |as_of| {
            let w = |label: &str, used_percent| Window {
                label: label.into(),
                used_percent,
                resets_at: None,
            };
            Some(Report {
                status: "ok",
                windows: vec![w("Session", 10.0), w("Week", 20.0), w("Week (Opus)", 30.0)],
                as_of,
                source: "app",
            })
        };
        let code = || Some((500, vec![("Week", 21.0, None), ("Session", 55.0, Some(1_709_209_815))]));
        assert_eq!(merge(app(900), code()), app(900));
        assert_eq!(merge(app(900), None), app(900));
        let m = merge(app(100), code()).unwrap();
        assert_eq!(
            m.windows.iter().map(|w| (w.label.as_str(), w.used_percent)).collect::<Vec<_>>(),
            [("Session", 55.0), ("Week", 21.0), ("Week (Opus)", 30.0)]
        );
        assert_eq!(m.windows[0].resets_at.as_deref(), Some("2024-02-29T12:30:15Z"));
        assert_eq!((m.source, m.as_of), ("code", 500));
        assert_eq!(merge(None, code()).unwrap().windows.len(), 2);
    }

    /// Reads this PC's real cache: `cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_cache() {
        let report = read().expect("no usage reply cached");
        for w in report.windows {
            println!("{}: {}% (resets {:?})", w.label, w.used_percent, w.resets_at);
        }
    }
}
