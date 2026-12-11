//! Clipboard history.
//!
//! A polling thread watches the clipboard sequence number and records
//! text, file and image copies into SQLite. Images are saved as bitmap
//! files beside the database. Content that its owner marks as private
//! (password managers do this) is never read or stored.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, State};

use crate::db;

/// Longest text kept per entry, in bytes.
const MAX_TEXT: usize = 64 * 1024;
/// Unpinned entries kept before the oldest are pruned.
const KEEP_UNPINNED: i64 = 300;
/// Images are big, so far fewer of them are kept.
const KEEP_IMAGES: i64 = 20;
const MAX_IMAGE: usize = 40 * 1024 * 1024;

/// Turns a clipboard bitmap (a header followed by pixels) into a `.bmp`
/// file by putting the 14-byte file header in front.
fn dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |i: usize| Some(u32::from_le_bytes(dib.get(i..i + 4)?.try_into().ok()?));
    let header = u32_at(0)? as usize;
    if header < 40 || header > dib.len() {
        return None;
    }
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let compression = u32_at(16)?;
    let used = u32_at(32)? as usize;
    let colors = match (used, bits) {
        (0, 1..=8) => 1usize << bits,
        (n, _) => n,
    };
    // BI_BITFIELDS keeps three colour masks after a plain header.
    let masks = if compression == 3 && header == 40 { 12 } else { 0 };
    let pixels = 14 + header + masks + colors.checked_mul(4)?;
    let mut out = Vec::with_capacity(14 + dib.len());
    out.extend(b"BM");
    out.extend(((14 + dib.len()) as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend((pixels as u32).to_le_bytes());
    out.extend(dib);
    Some(out)
}

/// Writes the image once, named by its contents, and returns the path.
fn save_image(dir: &Path, dib: &[u8]) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    dib.hash(&mut hasher);
    let path = dir.join(format!("{:016x}.bmp", hasher.finish()));
    if !path.exists() {
        std::fs::create_dir_all(dir).ok()?;
        std::fs::write(&path, dib_to_bmp(dib)?).ok()?;
    }
    Some(path.to_string_lossy().into_owned())
}

/// Drops the oldest unpinned images, then deletes any saved bitmap that
/// no entry points at. Only touches `.bmp` files inside `dir`.
fn prune_images(conn: &rusqlite::Connection, dir: &Path) {
    let _ = conn.execute(
        "DELETE FROM clips WHERE kind = 'image' AND pinned = 0 AND id NOT IN
         (SELECT id FROM clips WHERE kind = 'image' AND pinned = 0
          ORDER BY ts DESC, id DESC LIMIT ?1)",
        [KEEP_IMAGES],
    );
    let Ok(mut stmt) = conn.prepare("SELECT content FROM clips WHERE kind = 'image'") else {
        return;
    };
    let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) else {
        return;
    };
    let Ok(keep) = rows.collect::<Result<std::collections::HashSet<_>, _>>() else {
        return;
    };
    let Ok(files) = std::fs::read_dir(dir) else {
        return;
    };
    for f in files.flatten() {
        let path = f.path();
        if path.extension().is_some_and(|x| x == "bmp")
            && !keep.contains(path.to_string_lossy().as_ref())
        {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Where this run keeps copied images.
static IMAGE_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn prune_saved(conn: &rusqlite::Connection) {
    if let Some(dir) = IMAGE_DIR.get() {
        prune_images(conn, dir);
    }
}

#[derive(Serialize)]
pub struct Clip {
    pub id: i64,
    pub kind: String,
    pub content: String,
    pub pinned: bool,
    pub ts: i64,
}

fn now_ts() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `link`, `color` or plain `text`.
fn classify(text: &str) -> &'static str {
    let t = text.trim();
    let single_line = !t.contains(char::is_whitespace);
    if single_line && (t.starts_with("http://") || t.starts_with("https://")) {
        return "link";
    }
    if let Some(hex) = t.strip_prefix('#') {
        if matches!(hex.len(), 3 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return "color";
        }
    }
    let lower = t.to_ascii_lowercase();
    if (lower.starts_with("rgb(") || lower.starts_with("rgba(") || lower.starts_with("hsl("))
        && lower.ends_with(')')
        && t.len() < 40
    {
        return "color";
    }
    "text"
}

/// Inserts a copy, or moves an identical older entry back to the top.
fn record(conn: &rusqlite::Connection, kind: &str, content: &str) -> rusqlite::Result<()> {
    let bumped = conn.execute(
        "UPDATE clips SET ts = ?3 WHERE kind = ?1 AND content = ?2",
        rusqlite::params![kind, content, now_ts()],
    )?;
    if bumped == 0 {
        conn.execute(
            "INSERT INTO clips (kind, content, pinned, ts) VALUES (?1, ?2, 0, ?3)",
            rusqlite::params![kind, content, now_ts()],
        )?;
        conn.execute(
            "DELETE FROM clips WHERE pinned = 0 AND id NOT IN
             (SELECT id FROM clips WHERE pinned = 0 ORDER BY ts DESC, id DESC LIMIT ?1)",
            [KEEP_UNPINNED],
        )?;
    }
    Ok(())
}

#[cfg(windows)]
mod win {
    const CF_DIB: u32 = 8;
    const CF_UNICODETEXT: u32 = 13;
    const CF_HDROP: u32 = 15;
    const GMEM_MOVEABLE: u32 = 0x0002;

    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(hwnd: isize) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(format: u32) -> isize;
        fn SetClipboardData(format: u32, mem: isize) -> isize;
        fn IsClipboardFormatAvailable(format: u32) -> i32;
        fn RegisterClipboardFormatW(name: *const u16) -> u32;
        pub fn GetClipboardSequenceNumber() -> u32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> isize;
        fn GlobalLock(mem: isize) -> *mut u8;
        fn GlobalUnlock(mem: isize) -> i32;
        fn GlobalSize(mem: isize) -> usize;
        fn GlobalFree(mem: isize) -> isize;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn DragQueryFileW(drop: isize, index: u32, buf: *mut u16, max: u32) -> u32;
    }

    /// Closes the clipboard on every exit path.
    struct Guard;

    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }

    /// Another process may hold the clipboard for a moment; retry briefly.
    fn open(hwnd: isize) -> Option<Guard> {
        for _ in 0..8 {
            if unsafe { OpenClipboard(hwnd) } != 0 {
                return Some(Guard);
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        None
    }

    fn registered(name: &str) -> u32 {
        let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        unsafe { RegisterClipboardFormatW(wide.as_ptr()) }
    }

    /// Whether the clipboard owner asked history tools to stay away.
    unsafe fn is_private() -> bool {
        if IsClipboardFormatAvailable(registered(
            "ExcludeClipboardContentFromMonitorProcessing",
        )) != 0
        {
            return true;
        }
        let allow = registered("CanIncludeInClipboardHistory");
        if IsClipboardFormatAvailable(allow) != 0 {
            let mem = GetClipboardData(allow);
            if mem != 0 {
                let ptr = GlobalLock(mem);
                if !ptr.is_null() {
                    let value = (ptr as *const u32).read_unaligned();
                    GlobalUnlock(mem);
                    return value == 0;
                }
            }
        }
        false
    }

    pub enum Content {
        Text(String),
        Files(Vec<String>),
        /// A device-independent bitmap, header included.
        Image(Vec<u8>),
    }

    pub fn read() -> Option<Content> {
        let _guard = open(0)?;
        unsafe {
            if is_private() {
                return None;
            }
            if IsClipboardFormatAvailable(CF_HDROP) != 0 {
                let drop = GetClipboardData(CF_HDROP);
                if drop == 0 {
                    return None;
                }
                let count = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
                let mut files = Vec::new();
                for i in 0..count.min(100) {
                    let mut buf = [0u16; 1024];
                    let n = DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32);
                    if n > 0 {
                        files.push(String::from_utf16_lossy(&buf[..n as usize]));
                    }
                }
                return (!files.is_empty()).then_some(Content::Files(files));
            }
            // Text wins when both are offered (spreadsheet cells do that).
            if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
                let mem = GetClipboardData(CF_DIB);
                if mem == 0 {
                    return None;
                }
                let size = GlobalSize(mem);
                if size == 0 || size > super::MAX_IMAGE {
                    return None;
                }
                let ptr = GlobalLock(mem);
                if ptr.is_null() {
                    return None;
                }
                let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
                GlobalUnlock(mem);
                return Some(Content::Image(bytes));
            }
            let mem = GetClipboardData(CF_UNICODETEXT);
            if mem == 0 {
                return None;
            }
            let ptr = GlobalLock(mem) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let max = GlobalSize(mem) / 2;
            let mut len = 0;
            while len < max && *ptr.add(len) != 0 {
                len += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
            GlobalUnlock(mem);
            Some(Content::Text(text))
        }
    }

    /// Hands `bytes` to the clipboard under `format`. `hwnd` must be a
    /// real window: with a null owner `SetClipboardData` fails.
    fn write(hwnd: isize, format: u32, bytes: &[u8]) -> Result<(), String> {
        let _guard = open(hwnd).ok_or("clipboard is busy")?;
        unsafe {
            if EmptyClipboard() == 0 {
                return Err("could not clear the clipboard".into());
            }
            let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
            if mem == 0 {
                return Err("out of memory".into());
            }
            let ptr = GlobalLock(mem);
            if ptr.is_null() {
                GlobalFree(mem);
                return Err("could not lock memory".into());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            GlobalUnlock(mem);
            // On success the system owns the allocation.
            if SetClipboardData(format, mem) == 0 {
                GlobalFree(mem);
                return Err("could not set the clipboard".into());
            }
        }
        Ok(())
    }

    pub fn write_text(hwnd: isize, text: &str) -> Result<(), String> {
        let bytes: Vec<u8> = text
            .encode_utf16()
            .chain(Some(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        write(hwnd, CF_UNICODETEXT, &bytes)
    }

    pub fn write_image(hwnd: isize, dib: &[u8]) -> Result<(), String> {
        write(hwnd, CF_DIB, dib)
    }

    pub fn write_files(hwnd: isize, paths: &[&str]) -> Result<(), String> {
        // DROPFILES header: offset to list, point (x, y), fNC, fWide.
        let mut bytes: Vec<u8> = [20u32, 0, 0, 0, 1]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        for p in paths {
            bytes.extend(p.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes));
        }
        bytes.extend([0, 0]);
        write(hwnd, CF_HDROP, &bytes)
    }
}

#[cfg(windows)]
pub fn spawn(app: AppHandle, images: PathBuf) {
    use tauri::{Emitter, Manager};

    let _ = IMAGE_DIR.set(images.clone());
    std::thread::spawn(move || {
        let mut last_seq = unsafe { win::GetClipboardSequenceNumber() };
        loop {
            std::thread::sleep(std::time::Duration::from_millis(400));
            let seq = unsafe { win::GetClipboardSequenceNumber() };
            if seq == last_seq {
                continue;
            }
            last_seq = seq;
            let (kind, content) = match win::read() {
                Some(win::Content::Text(t)) => {
                    if t.trim().is_empty() || t.len() > MAX_TEXT {
                        continue;
                    }
                    (classify(&t), t)
                }
                Some(win::Content::Files(f)) => ("files", f.join("\n")),
                Some(win::Content::Image(dib)) => match save_image(&images, &dib) {
                    Some(path) => ("image", path),
                    None => continue,
                },
                None => continue,
            };
            let state = app.state::<db::Db>();
            let Ok(conn) = state.0.lock() else { continue };
            match record(&conn, kind, &content) {
                Ok(()) => {
                    if kind == "image" {
                        prune_images(&conn, &images);
                    }
                    drop(conn);
                    let _ = app.emit("clip://changed", ());
                }
                Err(e) => eprintln!("[clipboard] record failed: {e}"),
            }
        }
    });
}

#[cfg(not(windows))]
pub fn spawn(_app: AppHandle, _images: PathBuf) {}

#[tauri::command]
pub fn clip_list(state: State<'_, db::Db>) -> Result<Vec<Clip>, String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT id, kind, content, pinned, ts FROM clips
             ORDER BY pinned DESC, ts DESC, id DESC LIMIT 400",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Clip {
                id: r.get(0)?,
                kind: r.get(1)?,
                content: r.get(2)?,
                pinned: r.get::<_, i64>(3)? != 0,
                ts: r.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clip_copy(app: AppHandle, state: State<'_, db::Db>, id: i64) -> Result<(), String> {
    let (kind, content): (String, String) = {
        let conn = state.0.lock().map_err(|e| e.to_string())?;
        conn.query_row("SELECT kind, content FROM clips WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(|e| e.to_string())?
    };
    #[cfg(windows)]
    {
        use tauri::Manager;
        let hwnd = app
            .get_webview_window("main")
            .ok_or("window not found")?
            .hwnd()
            .map_err(|e| e.to_string())?
            .0 as isize;
        if kind == "files" {
            win::write_files(hwnd, &content.lines().collect::<Vec<_>>())
        } else if kind == "image" {
            let bmp = std::fs::read(&content).map_err(|e| e.to_string())?;
            win::write_image(hwnd, bmp.get(14..).ok_or("damaged image")?)
        } else {
            win::write_text(hwnd, &content)
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (app, kind, content);
        Err("clipboard is only supported on Windows".into())
    }
}

/// Puts files on the clipboard, ready to paste in Explorer.
#[tauri::command]
pub fn copy_files(app: AppHandle, paths: Vec<String>) -> Result<(), String> {
    #[cfg(windows)]
    {
        use tauri::Manager;
        let hwnd = app
            .get_webview_window("main")
            .ok_or("window not found")?
            .hwnd()
            .map_err(|e| e.to_string())?
            .0 as isize;
        win::write_files(hwnd, &paths.iter().map(String::as_str).collect::<Vec<_>>())
    }
    #[cfg(not(windows))]
    {
        let _ = (app, paths);
        Err("clipboard is only supported on Windows".into())
    }
}

#[tauri::command]
pub fn clip_pin(state: State<'_, db::Db>, id: i64, pinned: bool) -> Result<(), String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE clips SET pinned = ?2 WHERE id = ?1",
        rusqlite::params![id, pinned as i64],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clip_delete(state: State<'_, db::Db>, id: i64) -> Result<(), String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM clips WHERE id = ?1", [id])
        .map_err(|e| e.to_string())?;
    prune_saved(&conn);
    Ok(())
}

/// Clears the history; pinned entries stay.
#[tauri::command]
pub fn clip_clear(state: State<'_, db::Db>) -> Result<(), String> {
    let conn = state.0.lock().map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM clips WHERE pinned = 0", [])
        .map_err(|e| e.to_string())?;
    prune_saved(&conn);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{classify, dib_to_bmp, record};

    #[test]
    fn bitmap_gets_a_file_header_pointing_at_its_pixels() {
        // 40-byte header, 32 bits per pixel, one pixel.
        let mut dib = vec![0u8; 44];
        dib[0] = 40;
        dib[14] = 32;
        let bmp = dib_to_bmp(&dib).unwrap();
        assert_eq!(&bmp[..2], b"BM");
        assert_eq!(u32::from_le_bytes(bmp[10..14].try_into().unwrap()), 54);
        assert_eq!(&bmp[14..], &dib[..]);
        assert!(dib_to_bmp(&[1, 2, 3]).is_none());
    }

    #[test]
    fn classifies_common_copies() {
        assert_eq!(classify("https://getdroppy.app/features"), "link");
        assert_eq!(classify("see https://example.com now"), "text");
        assert_eq!(classify("#ff9f0a"), "color");
        assert_eq!(classify("rgb(10, 20, 30)"), "color");
        assert_eq!(classify("#hashtag"), "text");
        assert_eq!(classify("hello world"), "text");
    }

    #[test]
    fn recopy_moves_instead_of_duplicating_and_prunes() {
        let conn = crate::db::init(std::path::Path::new(":memory:")).unwrap();
        record(&conn, "text", "a").unwrap();
        record(&conn, "text", "a").unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM clips", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
        for i in 0..(super::KEEP_UNPINNED + 20) {
            record(&conn, "text", &format!("item {i}")).unwrap();
        }
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM clips", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, super::KEEP_UNPINNED);
    }
}
