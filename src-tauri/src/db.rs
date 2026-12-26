use rusqlite::Connection;
use std::path::Path;
use std::sync::Mutex;

pub struct Db(pub Mutex<Connection>);

const SCHEMA: &str = "
PRAGMA journal_mode=WAL;
CREATE TABLE IF NOT EXISTS events (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    app_name   TEXT NOT NULL,
    event_type TEXT NOT NULL,
    detail     TEXT,
    ts         INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_events_ts ON events(ts);
CREATE INDEX IF NOT EXISTS idx_events_app ON events(app_name);
-- How many events were tidied away, per local day. See `tidy`.
CREATE TABLE IF NOT EXISTS event_days (
    date  TEXT PRIMARY KEY,
    count INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS tasks (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    title        TEXT NOT NULL,
    notes        TEXT,
    due_date     TEXT,
    duration_min INTEGER,
    done         INTEGER NOT NULL DEFAULT 0,
    created_ts   INTEGER NOT NULL,
    done_ts      INTEGER
);
CREATE TABLE IF NOT EXISTS clips (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    kind    TEXT NOT NULL,
    content TEXT NOT NULL,
    pinned  INTEGER NOT NULL DEFAULT 0,
    ts      INTEGER NOT NULL
);
";

pub fn init(db_path: &Path) -> Result<Connection, rusqlite::Error> {
    let conn = Connection::open(db_path)?;
    conn.execute_batch(SCHEMA)?;
    migrate(&conn)?;
    Ok(conn)
}

/// Idempotent migrations for databases created by older versions.
fn migrate(conn: &Connection) -> Result<(), rusqlite::Error> {
    let has_due_date: bool = conn
        .prepare("SELECT 1 FROM pragma_table_info('tasks') WHERE name = 'due_date'")?
        .exists([])?;
    if !has_due_date {
        conn.execute_batch("ALTER TABLE tasks ADD COLUMN due_date TEXT;")?;
    }
    let has_done_ts: bool = conn
        .prepare("SELECT 1 FROM pragma_table_info('tasks') WHERE name = 'done_ts'")?
        .exists([])?;
    if !has_done_ts {
        conn.execute_batch("ALTER TABLE tasks ADD COLUMN done_ts INTEGER;")?;
    }
    Ok(())
}

pub fn insert(
    conn: &Connection,
    app_name: &str,
    event_type: &str,
    detail: Option<&str>,
    ts: i64,
) -> Result<i64, rusqlite::Error> {
    conn.execute(
        "INSERT INTO events (app_name, event_type, detail, ts) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![app_name, event_type, detail, ts],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn count_all(conn: &Connection) -> Result<i64, rusqlite::Error> {
    conn.query_row(
        "SELECT (SELECT COUNT(*) FROM events)
              + (SELECT COALESCE(SUM(count), 0) FROM event_days)",
        [],
        |row| row.get(0),
    )
}

/// Days of events kept in full; the heatmap shows 54.
const KEEP_DAYS: i64 = 60;
/// File saves kept per day. Copying one project folder can log a million.
pub const SAVES_PER_DAY: i64 = 2_000;

/// Drops old and surplus events, leaving their number per day behind, so
/// the totals, the streak and the heatmap read the same as before. Works
/// in small steps: other connections keep writing meanwhile.
pub fn tidy(conn: &Connection) -> Result<usize, rusqlite::Error> {
    conn.execute_batch(
        "DROP TABLE IF EXISTS temp.surplus;
         CREATE TEMP TABLE surplus (id INTEGER PRIMARY KEY);",
    )?;
    let found = conn.execute(
        "INSERT INTO temp.surplus
         SELECT id FROM (
             SELECT id, ts, event_type, ROW_NUMBER() OVER (
                 PARTITION BY event_type, date(ts, 'unixepoch', 'localtime') ORDER BY id
             ) AS nth FROM events
         )
         WHERE ts < CAST(strftime('%s', 'now') AS INTEGER) - ?1 * 86400
            OR (event_type = 'file_save' AND nth > ?2)",
        [KEEP_DAYS, SAVES_PER_DAY],
    )?;
    loop {
        let last: Option<i64> = conn.query_row(
            "SELECT MAX(id) FROM (SELECT id FROM temp.surplus ORDER BY id LIMIT 5000)",
            [],
            |row| row.get(0),
        )?;
        let Some(last) = last else { break };
        let step = conn.unchecked_transaction()?;
        step.execute(
            "INSERT INTO event_days (date, count)
             SELECT date(ts, 'unixepoch', 'localtime'), COUNT(*) FROM events
             WHERE id IN (SELECT id FROM temp.surplus WHERE id <= ?1) GROUP BY 1
             ON CONFLICT (date) DO UPDATE SET count = count + excluded.count",
            [last],
        )?;
        step.execute(
            "DELETE FROM events WHERE id IN (SELECT id FROM temp.surplus WHERE id <= ?1)",
            [last],
        )?;
        step.execute("DELETE FROM temp.surplus WHERE id <= ?1", [last])?;
        step.commit()?;
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    conn.execute_batch("DROP TABLE temp.surplus;")?;

    // Give the space back once a good part of the file is empty.
    let pages = |name: &str| conn.query_row(&format!("PRAGMA {name}"), [], |r| r.get::<_, i64>(0));
    if pages("freelist_count")? * 4 > pages("page_count")? {
        conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
    }
    Ok(found)
}

/// Tidies shortly after the start, then once a day.
pub fn spawn_tidy(path: std::path::PathBuf) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(20));
        loop {
            match init(&path).and_then(|conn| tidy(&conn)) {
                Ok(n) => eprintln!("[db] tidied {n} events"),
                Err(e) => eprintln!("[db] tidy failed: {e}"),
            }
            std::thread::sleep(std::time::Duration::from_secs(86_400));
        }
    });
}

#[derive(serde::Serialize)]
pub struct DayCount {
    pub date: String,
    pub count: i64,
}

#[derive(serde::Serialize)]
pub struct AppCount {
    pub app: String,
    pub count: i64,
}

#[derive(serde::Serialize)]
pub struct Stats {
    pub today: i64,
    pub total: i64,
    pub streak: i64,
    pub heatmap: Vec<DayCount>,
    pub top_apps: Vec<AppCount>,
}

pub fn get_stats(conn: &Connection) -> Result<Stats, rusqlite::Error> {
    let today: i64 = conn.query_row(
        "SELECT (SELECT COUNT(*) FROM events WHERE date(ts, 'unixepoch', 'localtime') = date('now', 'localtime'))
              + (SELECT COALESCE(SUM(count), 0) FROM event_days WHERE date = date('now', 'localtime'))",
        [],
        |row| row.get(0),
    )?;
    let total: i64 = count_all(conn)?;

    let active_days: Vec<String> = {
        let mut stmt =
            conn.prepare("SELECT d FROM (SELECT date(ts, 'unixepoch', 'localtime') d FROM events UNION SELECT date FROM event_days) WHERE d >= date('now', 'localtime', '-370 days') ORDER BY d DESC")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.collect::<Result<Vec<String>, _>>()?
    };
    let today_str: String = conn.query_row("SELECT date('now', 'localtime')", [], |row| {
        row.get(0)
    })?;
    let yesterday_str: String = conn.query_row(
        "SELECT date('now', 'localtime', '-1 day')",
        [],
        |row| row.get(0),
    )?;

    let mut streak: i64 = 0;
    if let Some(first) = active_days.first() {
        if first == &today_str || first == &yesterday_str {
            use std::collections::HashSet;
            let set: HashSet<&String> = active_days.iter().collect();
            let mut cursor = if first == &today_str {
                today_str.clone()
            } else {
                yesterday_str.clone()
            };
            while set.contains(&cursor) {
                streak += 1;
                let prev = chrono_next_minus(&cursor);
                cursor = prev;
            }
        }
    }

    let mut heatmap_stmt = conn.prepare(
        "SELECT d, SUM(c) FROM (
             SELECT date(ts, 'unixepoch', 'localtime') d, COUNT(*) c FROM events GROUP BY d
             UNION ALL SELECT date, count FROM event_days
         ) WHERE d >= date('now', 'localtime', '-53 days') GROUP BY d",
    )?;
    let heatmap = heatmap_stmt
        .query_map([], |row| {
            Ok(DayCount {
                date: row.get(0)?,
                count: row.get(1)?,
            })
        })?
        .collect::<Result<Vec<DayCount>, _>>()?;

    let mut apps_stmt = conn.prepare(
        "SELECT app_name, COUNT(*) c FROM events WHERE ts >= CAST(strftime('%s','now','-7 days') AS INTEGER) GROUP BY app_name ORDER BY c DESC LIMIT 5",
    )?;
    let top_apps = apps_stmt
        .query_map([], |row| {
            Ok(AppCount {
                app: row.get(0)?,
                count: row.get(1)?,
            })
        })?
        .collect::<Result<Vec<AppCount>, _>>()?;

    Ok(Stats {
        today,
        total,
        streak,
        heatmap,
        top_apps,
    })
}

pub fn recent_apps(conn: &Connection, limit: i64) -> Result<Vec<AppCount>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT app_name, COUNT(*) c FROM events WHERE ts >= CAST(strftime('%s','now','-7 days') AS INTEGER) GROUP BY app_name ORDER BY c DESC LIMIT ?1",
    )?;
    let apps = stmt
        .query_map(rusqlite::params![limit], |row| {
            Ok(AppCount {
                app: row.get(0)?,
                count: row.get(1)?,
            })
        })?
        .collect::<Result<Vec<AppCount>, _>>()?;
    Ok(apps)
}

#[derive(serde::Serialize, Clone)]
pub struct Task {
    pub id: i64,
    pub title: String,
    pub notes: Option<String>,
    pub due_date: Option<String>,
    pub duration_min: Option<i64>,
    pub done: bool,
    pub created_ts: i64,
    /// When it was completed. A finished task belongs to that day only.
    pub done_ts: Option<i64>,
}

pub fn add_task(
    conn: &Connection,
    title: &str,
    notes: Option<&str>,
    due_date: Option<&str>,
    duration_min: Option<i64>,
    ts: i64,
) -> Result<Task, rusqlite::Error> {
    conn.execute(
        "INSERT INTO tasks (title, notes, due_date, duration_min, created_ts) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![title, notes, due_date, duration_min, ts],
    )?;
    Ok(Task {
        id: conn.last_insert_rowid(),
        title: title.to_string(),
        notes: notes.map(|s| s.to_string()),
        due_date: due_date.map(|s| s.to_string()),
        duration_min,
        done: false,
        created_ts: ts,
        done_ts: None,
    })
}

fn row_to_task(row: &rusqlite::Row) -> Result<Task, rusqlite::Error> {
    Ok(Task {
        id: row.get(0)?,
        title: row.get(1)?,
        notes: row.get(2)?,
        due_date: row.get(3)?,
        duration_min: row.get(4)?,
        done: row.get::<_, i64>(5)? != 0,
        created_ts: row.get(6)?,
        done_ts: row.get(7)?,
    })
}

fn collect_tasks<P: rusqlite::Params>(
    stmt: &mut rusqlite::Statement<'_>,
    params: P,
) -> Result<Vec<Task>, rusqlite::Error> {
    let rows = stmt.query_map(params, |row| row_to_task(row))?;
    rows.collect()
}

/// Listing filters used by the UI.
/// - `day`         open tasks scheduled for `day`
/// - `unscheduled` open tasks without a due date
/// - `open`        every open task (dashboard preview)
/// - `recent`      recently completed, newest first
/// - `all`         every task — the store's single source of truth
pub fn list_tasks(
    conn: &Connection,
    filter: &str,
    day: Option<&str>,
) -> Result<Vec<Task>, rusqlite::Error> {
    let mut stmt;
    match (filter, day) {
        ("day", Some(d)) => {
            stmt = conn.prepare(
                "SELECT id, title, notes, due_date, duration_min, done, created_ts, done_ts FROM tasks WHERE done = 0 AND due_date = ?1 ORDER BY created_ts DESC LIMIT 100",
            )?;
            return collect_tasks(&mut stmt, [d]);
        }
        ("unscheduled", _) => {
            stmt = conn.prepare(
                "SELECT id, title, notes, due_date, duration_min, done, created_ts, done_ts FROM tasks WHERE done = 0 AND due_date IS NULL ORDER BY created_ts DESC LIMIT 100",
            )?;
        }
        ("recent", _) => {
            stmt = conn.prepare(
                "SELECT id, title, notes, due_date, duration_min, done, created_ts, done_ts FROM tasks WHERE done = 1 ORDER BY done_ts DESC LIMIT 20",
            )?;
        }
        ("all", _) => {
            stmt = conn.prepare(
                "SELECT id, title, notes, due_date, duration_min, done, created_ts, done_ts FROM tasks WHERE done = 0 OR done_ts IS NULL OR done_ts >= CAST(strftime('%s','now') AS INTEGER) - 5184000 ORDER BY done ASC, (CASE WHEN done = 1 THEN done_ts ELSE created_ts END) DESC LIMIT 500",
            )?;
        }
        _ => {
            stmt = conn.prepare(
                "SELECT id, title, notes, due_date, duration_min, done, created_ts, done_ts FROM tasks WHERE done = 0 ORDER BY (due_date IS NULL), due_date ASC, created_ts DESC LIMIT 100",
            )?;
        }
    }
    collect_tasks(&mut stmt, [])
}

pub fn set_task_done(conn: &Connection, id: i64, done: bool, ts: i64) -> Result<usize, rusqlite::Error> {
    conn.execute(
        "UPDATE tasks SET done = ?2, done_ts = ?3 WHERE id = ?1",
        rusqlite::params![id, done as i64, if done { Some(ts) } else { None }],
    )
}

pub fn set_task_duration(
    conn: &Connection,
    id: i64,
    duration_min: Option<i64>,
) -> Result<usize, rusqlite::Error> {
    conn.execute(
        "UPDATE tasks SET duration_min = ?2 WHERE id = ?1",
        rusqlite::params![id, duration_min],
    )
}

pub fn update_task(
    conn: &Connection,
    id: i64,
    title: &str,
    notes: Option<&str>,
    due_date: Option<&str>,
    duration_min: Option<i64>,
) -> Result<usize, rusqlite::Error> {
    conn.execute(
        "UPDATE tasks SET title = ?2, notes = ?3, due_date = ?4, duration_min = ?5 WHERE id = ?1",
        rusqlite::params![id, title, notes, due_date, duration_min],
    )
}

pub fn delete_task(conn: &Connection, id: i64) -> Result<usize, rusqlite::Error> {
    conn.execute("DELETE FROM tasks WHERE id = ?1", rusqlite::params![id])
}

fn chrono_next_minus(date: &str) -> String {
    // `date` is YYYY-MM-DD; returns the previous day without pulling in chrono.
    let parts: Vec<i64> = date.split('-').filter_map(|p| p.parse().ok()).collect();
    if parts.len() != 3 {
        return String::new();
    }
    let (mut y, mut m, mut d) = (parts[0], parts[1], parts[2]);
    d -= 1;
    if d == 0 {
        m -= 1;
        if m == 0 {
            m = 12;
            y -= 1;
        }
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        d = match m {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => {
                if leap {
                    29
                } else {
                    28
                }
            }
            _ => 30,
        };
    }
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
    }

    fn figures(conn: &Connection) -> String {
        let mut s = get_stats(conn).unwrap();
        s.heatmap.sort_by(|a, b| a.date.cmp(&b.date));
        s.top_apps.clear();
        serde_json::to_string(&s).unwrap()
    }

    #[test]
    fn tidying_keeps_every_figure() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let (now, day) = (now(), 86_400);
        for d in 0..100 {
            insert(&conn, "code.exe", "app_focus", None, now - d * day).unwrap();
        }
        for (age, n) in [(0, SAVES_PER_DAY + 40), (5, 3 * SAVES_PER_DAY), (80, 30)] {
            for _ in 0..n {
                insert(&conn, "Code", "file_save", Some("x"), now - age * day).unwrap();
            }
        }
        let before = figures(&conn);
        assert!(tidy(&conn).unwrap() > 0);
        assert_eq!(figures(&conn), before);
        let count = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM events WHERE event_type = 'file_save'"), 2 * SAVES_PER_DAY);
        assert_eq!(count("SELECT COUNT(*) FROM events WHERE ts < strftime('%s','now') - 61 * 86400"), 0);
        // A second run finds nothing to do.
        assert_eq!(tidy(&conn).unwrap(), 0);
        assert_eq!(figures(&conn), before);
    }

    /// Runs on a copy: `YADO_DB_COPY=… cargo test real_copy -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_copy() {
        let path = std::path::PathBuf::from(std::env::var("YADO_DB_COPY").unwrap());
        let conn = init(&path).unwrap();
        let size = || std::fs::metadata(&path).unwrap().len() / 1024;
        let (before, kb) = (figures(&conn), size());
        let start = std::time::Instant::now();
        let n = tidy(&conn).unwrap();
        println!("{n} events in {:?}, {kb} KB -> {} KB", start.elapsed(), size());
        assert_eq!(figures(&conn), before);
    }

    #[test]
    fn completion_time_is_reported_and_cleared_on_reopen() {
        let dir = std::env::temp_dir().join(format!("yado-db-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tasks.db");
        let _ = std::fs::remove_file(&path);
        let conn = init(&path).unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let task = add_task(&conn, "a", None, Some("2000-01-01"), None, now).unwrap();
        let old = add_task(&conn, "long ago", None, None, None, now).unwrap();

        set_task_done(&conn, task.id, true, now).unwrap();
        set_task_done(&conn, old.id, true, now - 90 * 86_400).unwrap();
        let all = list_tasks(&conn, "all", None).unwrap();
        assert_eq!(all.len(), 1, "completions older than 60 days drop out");
        assert_eq!(all[0].done_ts, Some(now));

        set_task_done(&conn, task.id, false, now).unwrap();
        let all = list_tasks(&conn, "all", None).unwrap();
        assert!(all.iter().any(|t| t.id == task.id && t.done_ts.is_none()));
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
