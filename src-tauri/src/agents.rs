//! Coding agents on this machine: which are working right now, when they
//! finish, and how many tokens they used.
//!
//! Strictly read-only. Only status fields and token counts are read;
//! credential files and conversation text are never touched.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter};

const POLL: Duration = Duration::from_millis(1500);
/// How far back usage is counted: enough to know your busiest week.
const WINDOW_SECS: i64 = 35 * 86_400;
/// Sessions silent longer than this are not listed.
const LISTED_SECS: i64 = 12 * 3_600;

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn mtime_ms(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn leaf(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_string()
}

/// `2026-12-11T07:08:09.123Z` -> unix seconds. Inputs are always UTC.
fn parse_utc(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (h, min, sec) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    // Days since 1970-01-01 (civil calendar).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3_600 + min * 60 + sec)
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl Tokens {
    fn add(&mut self, o: Tokens) {
        self.input += o.input;
        self.output += o.output;
        self.cache_read += o.cache_read;
        self.cache_write += o.cache_write;
    }

    fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }
}

#[derive(Clone, Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    /// `claude`, `codex`, `opencode`, `cursor` or `antigravity`.
    pub tool: &'static str,
    pub title: String,
    pub project: String,
    /// `running`, `waiting` or `idle`.
    pub status: &'static str,
    /// When the current status began, unix ms.
    pub since: i64,
    /// The agent's process, when the tool publishes it.
    pub pid: Option<u32>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct HourUsage {
    /// Unix seconds at the start of the hour.
    pub hour: i64,
    #[serde(flatten)]
    pub tokens: Tokens,
    pub cost: f64,
}

#[derive(Serialize, Clone)]
pub struct ToolUsage {
    pub tool: &'static str,
    pub hours: Vec<HourUsage>,
}

/// Cursor records AI edits, not tokens.
#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CursorUse {
    /// The latest AI edit, unix ms; 0 if there is none.
    pub last_used: i64,
    pub week: i64,
    pub month: i64,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub tools: Vec<ToolUsage>,
    pub cursor: CursorUse,
    /// When an Antigravity conversation last changed, unix ms; 0 if never.
    pub antigravity_last_used: i64,
    /// Tools with data folders on this machine.
    pub installed: Vec<&'static str>,
    pub codex_limits: Vec<Limit>,
}

/// A plan limit as the tool itself reports it.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Limit {
    pub window_minutes: u64,
    pub used_percent: f64,
    /// Unix seconds.
    pub resets_at: Option<i64>,
}

/// Codex puts these beside its token counts when signed in with a plan.
fn parse_limits(rate_limits: &Value, seen_at: i64) -> Vec<Limit> {
    ["primary", "secondary"]
        .iter()
        .filter_map(|k| {
            let l = &rate_limits[*k];
            Some(Limit {
                window_minutes: l["window_minutes"].as_u64().unwrap_or(0),
                used_percent: l["used_percent"].as_f64()?,
                resets_at: l["resets_at"]
                    .as_i64()
                    .or_else(|| l["resets_in_seconds"].as_i64().map(|s| seen_at + s)),
            })
        })
        .collect()
}

// ---------- incremental line reading ----------

/// Reads only the complete lines appended since the previous call.
fn new_lines(path: &Path, offset: &mut u64, mut each: impl FnMut(&str)) {
    let Ok(mut file) = std::fs::File::open(path) else {
        return;
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    if len < *offset {
        *offset = 0; // rewritten
    }
    if len == *offset || file.seek(SeekFrom::Start(*offset)).is_err() {
        return;
    }
    let mut reader = std::io::BufReader::new(file.take(len - *offset));
    let mut line = Vec::new();
    loop {
        line.clear();
        match std::io::BufRead::read_until(&mut reader, b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            // A line still being written is left for next time.
            Ok(_) if line.last() != Some(&b'\n') => break,
            Ok(n) => {
                *offset += n as u64;
                if let Ok(text) = std::str::from_utf8(&line) {
                    each(text);
                }
            }
        }
    }
}

fn walk_jsonl(dir: &Path, depth: u8, newer_than_ms: i64, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        if path.is_dir() {
            if depth > 0 {
                walk_jsonl(&path, depth - 1, newer_than_ms, out);
            }
        } else if path.extension().is_some_and(|x| x == "jsonl") && mtime_ms(&path) >= newer_than_ms
        {
            out.push(path);
        }
    }
}

// ---------- Claude Code ----------

/// One API response. Transcripts repeat it once per content block, so
/// entries are keyed by message id.
#[derive(Default)]
struct ClaudeUsage {
    offsets: HashMap<PathBuf, u64>,
    messages: HashMap<String, (i64, Tokens)>,
}

impl ClaudeUsage {
    fn line(&mut self, line: &str) {
        if !line.contains("\"usage\"") {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let m = &v["message"];
        let (Some(id), Some(u)) = (m["id"].as_str(), m["usage"].as_object()) else {
            return;
        };
        if m["model"].as_str() == Some("<synthetic>") {
            return;
        }
        let Some(ts) = v["timestamp"].as_str().and_then(parse_utc) else {
            return;
        };
        let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
        let t = Tokens {
            input: n("input_tokens"),
            output: n("output_tokens"),
            cache_read: n("cache_read_input_tokens"),
            cache_write: n("cache_creation_input_tokens"),
        };
        let slot = self.messages.entry(id.to_string()).or_insert((ts, t));
        if t.total() > slot.1.total() {
            slot.1 = t;
        }
    }

    fn refresh(&mut self, home: &Path) {
        let cutoff = now_ms() - WINDOW_SECS * 1000;
        let mut files = Vec::new();
        walk_jsonl(&home.join(".claude/projects"), 4, cutoff, &mut files);
        for f in files {
            let mut offset = self.offsets.get(&f).copied().unwrap_or(0);
            new_lines(&f, &mut offset, |l| self.line(l));
            self.offsets.insert(f, offset);
        }
        self.messages.retain(|_, (ts, _)| *ts * 1000 >= cutoff);
    }
}

#[cfg(windows)]
pub fn process_alive(pid: u32) -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn GetExitCodeProcess(handle: isize, code: *mut u32) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }
    const QUERY_LIMITED: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    unsafe {
        let h = OpenProcess(QUERY_LIMITED, 0, pid);
        if h == 0 {
            return false;
        }
        let mut code = 0;
        let ok = GetExitCodeProcess(h, &mut code) != 0;
        CloseHandle(h);
        ok && code == STILL_ACTIVE
    }
}

#[cfg(not(windows))]
pub fn process_alive(pid: u32) -> bool {
    extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    // Signal 0 only asks whether the process is there.
    i32::try_from(pid).is_ok_and(|pid| pid > 0 && unsafe { kill(pid, 0) } == 0)
}

fn claude_sessions(home: &Path, alive: impl Fn(u32) -> bool) -> Vec<Session> {
    let Ok(entries) = std::fs::read_dir(home.join(".claude/sessions")) else {
        return Vec::new();
    };
    entries
        .flatten()
        // Only the status files; the neighbouring *.key files are secrets.
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok()?;
            let pid = v["pid"].as_u64()? as u32;
            if !alive(pid) {
                return None;
            }
            let project = leaf(v["cwd"].as_str().unwrap_or(""));
            Some(Session {
                id: v["sessionId"].as_str()?.to_string(),
                tool: "claude",
                title: v["name"].as_str().unwrap_or(&project).to_string(),
                project,
                status: match v["status"].as_str() {
                    Some("busy") => "running",
                    Some("waiting") => "waiting",
                    _ => "idle",
                },
                since: v["statusUpdatedAt"]
                    .as_i64()
                    .or_else(|| v["startedAt"].as_i64())
                    .unwrap_or(0),
                pid: Some(pid),
            })
        })
        .collect()
}

// ---------- Codex ----------

#[derive(Default)]
struct Rollout {
    offset: u64,
    id: String,
    cwd: String,
    running: bool,
    since: i64,
    /// Running totals are cumulative; usage is the step between them.
    last_total: (u64, u64, u64),
    usage: Vec<(i64, Tokens)>,
    /// Newest plan limits, with when they were written.
    limits: Option<(i64, Vec<Limit>)>,
}

impl Rollout {
    fn line(&mut self, line: &str) {
        let interesting = ["\"token_count\"", "\"session_meta\"", "\"task_started\"", "\"task_complete\"", "\"turn_aborted\""]
            .iter()
            .any(|k| line.contains(k));
        if !interesting {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let p = &v["payload"];
        if v["type"] == "session_meta" {
            self.id = p["id"].as_str().unwrap_or_default().to_string();
            self.cwd = p["cwd"].as_str().unwrap_or_default().to_string();
            return;
        }
        if v["type"] != "event_msg" {
            return;
        }
        let ts = v["timestamp"].as_str().and_then(parse_utc).unwrap_or(0);
        match p["type"].as_str() {
            Some("task_started") => {
                self.running = true;
                self.since = ts * 1000;
            }
            Some("task_complete") | Some("turn_aborted") => {
                self.running = false;
                self.since = ts * 1000;
            }
            Some("token_count") => {
                let limits = parse_limits(&p["rate_limits"], ts);
                if !limits.is_empty() {
                    self.limits = Some((ts, limits));
                }
                let t = &p["info"]["total_token_usage"];
                let Some(input) = t["input_tokens"].as_u64() else {
                    return;
                };
                let cached = t["cached_input_tokens"].as_u64().unwrap_or(0);
                let output = t["output_tokens"].as_u64().unwrap_or(0);
                let (mut li, mut lc, mut lo) = self.last_total;
                if input < li || output < lo {
                    (li, lc, lo) = (0, 0, 0); // counter restarted
                }
                self.last_total = (input, cached, output);
                let d_cached = cached.saturating_sub(lc);
                let step = Tokens {
                    input: (input - li).saturating_sub(d_cached),
                    output: output - lo,
                    cache_read: d_cached,
                    cache_write: 0,
                };
                if step.total() > 0 {
                    self.usage.push((ts, step));
                }
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct Codex {
    files: HashMap<PathBuf, Rollout>,
}

impl Codex {
    fn refresh(&mut self, home: &Path) -> Vec<Session> {
        let now = now_ms();
        let mut files = Vec::new();
        walk_jsonl(&home.join(".codex/sessions"), 4, now - WINDOW_SECS * 1000, &mut files);
        let mut sessions = Vec::new();
        for f in files {
            let modified = mtime_ms(&f);
            let r = self.files.entry(f.clone()).or_default();
            let mut offset = r.offset;
            new_lines(&f, &mut offset, |l| r.line(l));
            r.offset = offset;
            if now - modified > LISTED_SECS * 1000 {
                continue;
            }
            // A crash leaves "running" behind; fifteen silent minutes ends it.
            let running = r.running && now - modified < 15 * 60_000;
            let project = leaf(&r.cwd);
            sessions.push(Session {
                id: r.id.clone(),
                tool: "codex",
                title: project.clone(),
                project,
                status: if running { "running" } else { "idle" },
                since: r.since,
                pid: None,
            });
        }
        sessions
    }
}

// ---------- OpenCode ----------

fn open_readonly(path: &Path) -> Option<rusqlite::Connection> {
    use rusqlite::OpenFlags;
    let conn =
        rusqlite::Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    conn.busy_timeout(Duration::from_millis(200)).ok()?;
    Some(conn)
}

fn opencode_db(home: &Path) -> PathBuf {
    home.join(".local/share/opencode/opencode.db")
}

fn opencode_sessions(home: &Path) -> Option<Vec<Session>> {
    let conn = open_readonly(&opencode_db(home))?;
    let now = now_ms();
    let mut stmt = conn
        .prepare(
            "SELECT id, title, directory, time_busy, time_idle, time_updated FROM session_v2
             WHERE parent_id IS NULL AND time_updated > ?1
             ORDER BY time_updated DESC LIMIT 8",
        )
        .ok()?;
    let rows = stmt
        .query_map([now - LISTED_SECS * 1000], |r| {
            let busy: Option<i64> = r.get(3)?;
            let idle: Option<i64> = r.get(4)?;
            let updated: i64 = r.get(5)?;
            // Busy since the last time it went idle, and still writing
            // recently enough not to be a leftover from a crash.
            let running = busy.is_some_and(|b| b > idle.unwrap_or(0))
                && now - updated.max(busy.unwrap_or(0)) < 15 * 60_000;
            let dir: Option<String> = r.get(2)?;
            let project = leaf(dir.as_deref().unwrap_or(""));
            Ok(Session {
                id: r.get(0)?,
                tool: "opencode",
                pid: None,
                title: r
                    .get::<_, Option<String>>(1)?
                    .unwrap_or_else(|| project.clone()),
                project,
                status: if running { "running" } else { "idle" },
                since: if running {
                    busy.unwrap_or(updated)
                } else {
                    idle.unwrap_or(updated)
                },
            })
        })
        .ok()?;
    rows.collect::<Result<_, _>>().ok()
}

fn opencode_usage(home: &Path) -> Option<Vec<(i64, Tokens, f64)>> {
    let conn = open_readonly(&opencode_db(home))?;
    let mut stmt = conn
        .prepare(
            "SELECT time_created / 1000,
                    COALESCE(json_extract(data, '$.tokens.input'), 0),
                    COALESCE(json_extract(data, '$.tokens.output'), 0)
                      + COALESCE(json_extract(data, '$.tokens.reasoning'), 0),
                    COALESCE(json_extract(data, '$.tokens.cache.read'), 0),
                    COALESCE(json_extract(data, '$.tokens.cache.write'), 0),
                    COALESCE(json_extract(data, '$.cost'), 0.0)
             FROM session_message
             WHERE type = 'assistant' AND time_created > ?1",
        )
        .ok()?;
    let rows = stmt
        .query_map([now_ms() - WINDOW_SECS * 1000], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                Tokens {
                    input: r.get::<_, i64>(1)?.max(0) as u64,
                    output: r.get::<_, i64>(2)?.max(0) as u64,
                    cache_read: r.get::<_, i64>(3)?.max(0) as u64,
                    cache_write: r.get::<_, i64>(4)?.max(0) as u64,
                },
                r.get::<_, f64>(5)?,
            ))
        })
        .ok()?;
    rows.collect::<Result<_, _>>().ok()
}

// ---------- Cursor ----------

/// Cursor publishes no status, so a transcript written in the last 45 s
/// counts as working.
fn cursor_sessions(home: &Path) -> Vec<Session> {
    let now = now_ms();
    let mut out = Vec::new();
    let Ok(projects) = std::fs::read_dir(home.join(".cursor/projects")) else {
        return out;
    };
    for p in projects.flatten() {
        let name = p.file_name().to_string_lossy().into_owned();
        let project = name.rsplit('-').next().unwrap_or(&name).to_string();
        let mut files = Vec::new();
        walk_jsonl(
            &p.path().join("agent-transcripts"),
            1,
            now - LISTED_SECS * 1000,
            &mut files,
        );
        for f in files {
            let modified = mtime_ms(&f);
            out.push(Session {
                id: f
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                tool: "cursor",
                pid: None,
                title: project.clone(),
                project: project.clone(),
                status: if now - modified < 45_000 {
                    "running"
                } else {
                    "idle"
                },
                since: modified,
            });
        }
    }
    out
}

fn cursor_use(home: &Path, now: i64) -> Option<CursorUse> {
    const DAY: i64 = 86_400_000;
    let conn = open_readonly(&home.join(".cursor/ai-tracking/ai-code-tracking.db"))?;
    conn.query_row(
        "SELECT COALESCE(MAX(timestamp), 0),
                COUNT(CASE WHEN timestamp >= ?1 THEN 1 END),
                COUNT(CASE WHEN timestamp >= ?2 THEN 1 END)
         FROM ai_code_hashes",
        [now - 7 * DAY, now - 30 * DAY],
        |r| {
            Ok(CursorUse {
                last_used: r.get(0)?,
                week: r.get(1)?,
                month: r.get(2)?,
            })
        },
    )
    .ok()
}

// ---------- Antigravity ----------

/// Antigravity publishes nothing readable, so a conversation file written
/// in the last 45 s counts as working.
fn antigravity_sessions(home: &Path) -> Vec<Session> {
    let now = now_ms();
    let Ok(entries) = std::fs::read_dir(home.join(".gemini/antigravity/conversations")) else {
        return Vec::new();
    };
    let mut newest: HashMap<String, i64> = HashMap::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let id = name.split('.').next().unwrap_or(&name).to_string();
        let slot = newest.entry(id).or_default();
        *slot = (*slot).max(mtime_ms(&e.path()));
    }
    newest
        .into_iter()
        .filter(|(_, modified)| now - modified < LISTED_SECS * 1000)
        .map(|(id, modified)| Session {
            id,
            tool: "antigravity",
            pid: None,
            title: "Antigravity".into(),
            project: String::new(),
            status: if now - modified < 45_000 {
                "running"
            } else {
                "idle"
            },
            since: modified,
        })
        .collect()
}

// ---------- finish detection ----------

#[derive(Default)]
struct Watch {
    running_since: Option<i64>,
    quiet_polls: u8,
}

#[derive(Default)]
struct Finishes {
    watched: HashMap<(&'static str, String), Watch>,
}

impl Finishes {
    /// Sessions that were working for at least `min_secs` and have now
    /// been idle for two polls in a row. Waiting on you is not finished.
    fn observe(&mut self, sessions: &[Session], now: i64, min_secs: u64) -> Vec<(Session, i64)> {
        let mut done = Vec::new();
        for s in sessions {
            let w = self.watched.entry((s.tool, s.id.clone())).or_default();
            if s.status == "running" {
                w.quiet_polls = 0;
                if w.running_since.is_none() {
                    w.running_since = Some(if s.since > 0 { s.since.min(now) } else { now });
                }
                continue;
            }
            if s.status == "waiting" {
                w.quiet_polls = 0;
                continue;
            }
            let Some(start) = w.running_since else {
                continue;
            };
            w.quiet_polls += 1;
            if w.quiet_polls >= 2 {
                w.running_since = None;
                let lasted = now - start;
                if lasted >= min_secs as i64 * 1000 {
                    done.push((s.clone(), lasted / 1000));
                }
            }
        }
        done
    }
}

// ---------- the service ----------

#[derive(Default)]
struct Store {
    live: Vec<Session>,
    codex_usage: Vec<(i64, Tokens)>,
    codex_limits: Vec<Limit>,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

pub fn home() -> PathBuf {
    // Dev builds can be pointed at a scratch folder for testing.
    #[cfg(debug_assertions)]
    if let Ok(p) = std::env::var("YADO_AGENTS_HOME") {
        return PathBuf::from(p);
    }
    dirs::home_dir().unwrap_or_default()
}

fn tool_name(tool: &str) -> &'static str {
    match tool {
        "claude" => "Claude",
        "codex" => "Codex",
        "opencode" => "OpenCode",
        "antigravity" => "Antigravity",
        _ => "Cursor",
    }
}

fn duration_text(secs: i64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {}s", secs / 60, secs % 60)
    } else {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    }
}

pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || {
        let home = home();
        let mut finishes = Finishes::default();
        let mut waiting: Vec<String> = Vec::new();
        let mut codex = Codex::default();
        let mut opencode = Vec::new();
        loop {
            let mut live = claude_sessions(&home, process_alive);
            live.extend(codex.refresh(&home));
            // A busy database just means "keep last answer".
            if let Some(o) = opencode_sessions(&home) {
                opencode = o;
            }
            live.extend(opencode.iter().cloned());
            live.extend(cursor_sessions(&home));
            live.extend(antigravity_sessions(&home));
            live.sort_by_key(|s| (s.status == "idle", -s.since));

            let prefs = crate::notify::prefs(&app);
            for (s, secs) in finishes.observe(&live, now_ms(), prefs.agent_min_secs) {
                // These two only have a guessed "finished".
                let guessed = matches!(s.tool, "cursor" | "antigravity");
                let wanted = prefs.agent_alerts && (!guessed || prefs.cursor_alerts);
                if wanted {
                    crate::notify::announce(
                        &app,
                        "agentDone",
                        format!("{} finished", tool_name(s.tool)),
                        format!("{} · {}", s.title, duration_text(secs)),
                    );
                }
            }
            // A session that says it waits, or one with a request open in the
            // notch. Both name the session, so it is announced once.
            let mut needy: Vec<(&'static str, String, String)> = live
                .iter()
                .filter(|s| s.status == "waiting")
                .map(|s| (s.tool, s.id.clone(), s.title.clone()))
                .collect();
            for r in crate::claude_link::agent_requests() {
                if needy.iter().all(|(_, id, _)| *id != r.session_id) {
                    needy.push(("claude", r.session_id, r.project));
                }
            }
            for (tool, id, title) in &needy {
                if !waiting.contains(id) && prefs.agent_alerts {
                    crate::notify::announce(
                        &app,
                        "agentWaiting",
                        format!("{} needs you", tool_name(tool)),
                        title.clone(),
                    );
                }
            }
            waiting = needy.into_iter().map(|(_, id, _)| id).collect();

            crate::claude_link::settle(|id| {
                live.iter()
                    .find(|s| s.tool == "claude" && s.id == id)
                    .map(|s| s.status == "waiting")
            });

            let changed = {
                let Ok(mut guard) = STORE.lock() else {
                    return;
                };
                let store = guard.get_or_insert_with(Store::default);
                let changed = store.live != live;
                if let Some((_, limits)) = codex
                    .files
                    .values()
                    .filter_map(|r| r.limits.as_ref())
                    .max_by_key(|(ts, _)| *ts)
                {
                    store.codex_limits = limits.clone();
                }
                store.live = live.clone();
                let entries: usize = codex.files.values().map(|r| r.usage.len()).sum();
                if entries != store.codex_usage.len() {
                    store.codex_usage = codex
                        .files
                        .values()
                        .flat_map(|r| r.usage.iter().copied())
                        .collect();
                }
                changed
            };
            if changed {
                let _ = app.emit("agents://live", &live);
            }
            std::thread::sleep(POLL);
        }
    });
}

fn by_hour(tool: &'static str, entries: impl Iterator<Item = (i64, Tokens, f64)>) -> ToolUsage {
    let mut hours: BTreeMap<i64, (Tokens, f64)> = BTreeMap::new();
    for (ts, t, cost) in entries {
        let slot = hours.entry(ts - ts.rem_euclid(3600)).or_default();
        slot.0.add(t);
        slot.1 += cost;
    }
    ToolUsage {
        tool,
        hours: hours
            .into_iter()
            .map(|(hour, (tokens, cost))| HourUsage { hour, tokens, cost })
            .collect(),
    }
}

fn collect_usage() -> Usage {
    let home = home();
    // Claude transcripts are large; their reader lives outside the shared
    // lock so a first scan never stalls the live status.
    static CLAUDE: Mutex<Option<ClaudeUsage>> = Mutex::new(None);
    let mut tools = Vec::new();
    let mut codex_limits = Vec::new();
    if let Ok(mut guard) = CLAUDE.lock() {
        let c = guard.get_or_insert_with(ClaudeUsage::default);
        c.refresh(&home);
        tools.push(by_hour(
            "claude",
            c.messages.values().map(|(ts, t)| (*ts, *t, 0.0)),
        ));
    }
    if let Ok(guard) = STORE.lock() {
        if let Some(store) = guard.as_ref() {
            codex_limits = store.codex_limits.clone();
            let cutoff = now_ms() / 1000 - WINDOW_SECS;
            tools.push(by_hour(
                "codex",
                store
                    .codex_usage
                    .iter()
                    .filter(|(ts, _)| *ts >= cutoff)
                    .map(|(ts, t)| (*ts, *t, 0.0)),
            ));
        }
    }
    if let Some(entries) = opencode_usage(&home) {
        tools.push(by_hour("opencode", entries.into_iter()));
    }
    tools.retain(|t| !t.hours.is_empty());
    Usage {
        tools,
        cursor: cursor_use(&home, now_ms()).unwrap_or_default(),
        antigravity_last_used: std::fs::read_dir(home.join(".gemini/antigravity/conversations"))
            .map(|d| d.flatten().map(|e| mtime_ms(&e.path())).max().unwrap_or(0))
            .unwrap_or(0),
        installed: [
            ("claude", ".claude"),
            ("codex", ".codex"),
            ("opencode", ".local/share/opencode"),
            ("cursor", ".cursor"),
            ("antigravity", ".gemini/antigravity"),
        ]
        .iter()
        .filter(|(_, dir)| home.join(dir).is_dir())
        .map(|(tool, _)| *tool)
        .collect(),
        codex_limits,
    }
}

#[tauri::command]
pub fn agents_live() -> Vec<Session> {
    STORE
        .lock()
        .ok()
        .and_then(|s| s.as_ref().map(|s| s.live.clone()))
        .unwrap_or_default()
}

#[tauri::command]
pub async fn agents_usage() -> Usage {
    tauri::async_runtime::spawn_blocking(collect_usage)
        .await
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_utc_timestamps() {
        assert_eq!(parse_utc("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(parse_utc("2026-12-11T00:00:00Z"), Some(1_796_947_200));
        assert_eq!(parse_utc("2024-02-29T12:30:15Z"), Some(1_709_209_815));
    }

    #[test]
    fn claude_counts_each_message_once() {
        let mut u = ClaudeUsage::default();
        let line = |id: &str, out: u64| {
            format!(
                r#"{{"timestamp":"2026-12-11T10:00:00Z","message":{{"id":"{id}","model":"m","usage":{{"input_tokens":10,"output_tokens":{out},"cache_read_input_tokens":100}}}}}}"#
            )
        };
        u.line(&line("a", 5));
        u.line(&line("a", 5));
        u.line(&line("a", 7));
        u.line(&line("b", 1));
        assert_eq!(u.messages.len(), 2);
        assert_eq!(u.messages["a"].1.output, 7);
    }

    #[test]
    fn codex_uses_steps_between_cumulative_totals() {
        let mut r = Rollout::default();
        let count = |i: u64, c: u64, o: u64| {
            format!(
                r#"{{"timestamp":"2026-12-11T10:00:00Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{i},"cached_input_tokens":{c},"output_tokens":{o}}}}}}}}}"#
            )
        };
        r.line(&count(100, 0, 10));
        r.line(&count(100, 0, 10)); // repeated event adds nothing
        r.line(&count(300, 150, 30));
        let mut sum = Tokens::default();
        r.usage.iter().for_each(|(_, t)| sum.add(*t));
        assert_eq!(sum.input, 150);
        assert_eq!(sum.cache_read, 150);
        assert_eq!(sum.output, 30);
    }

    #[test]
    fn finish_needs_a_long_enough_run_and_two_quiet_polls() {
        let session = |status: &'static str, since: i64| Session {
            id: "s".into(),
            tool: "claude",
            title: "t".into(),
            project: "p".into(),
            status,
            since,
            pid: None,
        };
        let mut f = Finishes::default();
        // Seen idle first: nothing to report.
        assert!(f.observe(&[session("idle", 0)], 1_000, 20).is_empty());
        assert!(f.observe(&[session("running", 1_000)], 1_000, 20).is_empty());
        assert!(f.observe(&[session("idle", 0)], 60_000, 20).is_empty());
        // A flicker back to running resets the quiet count.
        assert!(f.observe(&[session("running", 1_000)], 61_000, 20).is_empty());
        assert!(f.observe(&[session("idle", 0)], 62_000, 20).is_empty());
        let done = f.observe(&[session("idle", 0)], 63_000, 20);
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].1, 62);
        // Pausing to ask a question is not finishing.
        f.observe(&[session("running", 70_000)], 70_000, 20);
        assert!(f.observe(&[session("waiting", 0)], 95_000, 20).is_empty());
        assert!(f.observe(&[session("waiting", 0)], 96_000, 20).is_empty());
        // Short turns stay quiet.
        f.observe(&[session("idle", 0)], 97_000, 20);
        f.observe(&[session("idle", 0)], 98_000, 20);
        f.observe(&[session("running", 100_000)], 100_000, 20);
        f.observe(&[session("idle", 0)], 105_000, 20);
        assert!(f.observe(&[session("idle", 0)], 106_000, 20).is_empty());
    }

    #[test]
    fn codex_limits_accept_both_reset_formats() {
        let v: Value = serde_json::from_str(
            r#"{"primary":{"used_percent":12.5,"window_minutes":300,"resets_in_seconds":60},
                "secondary":{"used_percent":40,"window_minutes":10080,"resets_at":5000}}"#,
        )
        .unwrap();
        let l = parse_limits(&v, 1000);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].resets_at, Some(1060));
        assert_eq!(l[1].resets_at, Some(5000));
        assert!(parse_limits(&Value::Null, 0).is_empty());
    }

    #[test]
    fn claude_sessions_skip_dead_processes_and_key_files() {
        let root = std::env::temp_dir().join(format!("yado-agents-test-{}", std::process::id()));
        let dir = root.join(".claude/sessions");
        std::fs::create_dir_all(&dir).unwrap();
        let file = |pid: u32| {
            format!(r#"{{"pid":{pid},"sessionId":"s{pid}","cwd":"C:\\work\\demo","status":"busy"}}"#)
        };
        std::fs::write(dir.join("1.json"), file(1)).unwrap();
        std::fs::write(dir.join("2.json"), file(2)).unwrap();
        std::fs::write(dir.join("1.abc.key"), "secret").unwrap();
        let found = claude_sessions(&root, |pid| pid == 1);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].status, "running");
        assert_eq!(found[0].project, "demo");
    }
}
