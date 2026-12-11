//! File tray support: metadata, shell thumbnails, opening files, and the
//! "a download just landed" watcher.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub path: String,
    pub exists: bool,
    pub is_dir: bool,
    pub size: u64,
}

#[tauri::command]
pub fn file_info(paths: Vec<String>) -> Vec<FileInfo> {
    paths
        .into_iter()
        .map(|path| {
            let meta = std::fs::metadata(&path).ok();
            FileInfo {
                exists: meta.is_some(),
                is_dir: meta.as_ref().is_some_and(|m| m.is_dir()),
                size: meta.map(|m| m.len()).unwrap_or(0),
                path,
            }
        })
        .collect()
}

/// The same thumbnail Explorer shows (picture preview, video frame, PDF
/// page, or the file type's icon), as a PNG data URL.
#[tauri::command]
pub async fn file_thumb(path: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || thumbnail_png(Path::new(&path)))
        .await
        .ok()?
        .map(|png| {
            format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(png)
            )
        })
}

#[cfg(windows)]
fn thumbnail_png(path: &Path) -> Option<Vec<u8>> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, DIB_RGB_COLORS, HGDIOBJ,
    };
    use windows::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, IBindCtx, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK,
    };

    const EDGE: i32 = 128;

    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None::<&IBindCtx>)
                    .ok()?;
            let bitmap = factory
                .GetImage(SIZE { cx: EDGE, cy: EDGE }, SIIGBF_BIGGERSIZEOK)
                .ok()?;

            let mut meta = BITMAP::default();
            let got = GetObjectW(
                HGDIOBJ(bitmap.0),
                std::mem::size_of::<BITMAP>() as i32,
                Some(&mut meta as *mut _ as *mut _),
            );
            let (w, h) = (meta.bmWidth, meta.bmHeight.abs());
            if got == 0 || w <= 0 || h <= 0 || w > 2048 || h > 2048 {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                return None;
            }

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            let dc = CreateCompatibleDC(None);
            let lines = GetDIBits(
                dc,
                bitmap,
                0,
                h as u32,
                Some(pixels.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            let _ = DeleteDC(dc);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            if lines == 0 {
                return None;
            }

            // BGRA (premultiplied) -> straight RGBA. Some providers leave
            // alpha at zero everywhere, which means "opaque".
            let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);
            for p in pixels.chunks_exact_mut(4) {
                p.swap(0, 2);
                if !has_alpha {
                    p[3] = 255;
                } else if p[3] != 0 && p[3] != 255 {
                    let a = p[3] as u32;
                    for c in &mut p[..3] {
                        *c = ((*c as u32 * 255) / a).min(255) as u8;
                    }
                }
            }

            let img = image::RgbaImage::from_raw(w as u32, h as u32, pixels)?;
            let mut png = std::io::Cursor::new(Vec::new());
            img.write_to(&mut png, image::ImageFormat::Png).ok()?;
            Some(png.into_inner())
        })();
        if com.is_ok() {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
fn thumbnail_png(_path: &Path) -> Option<Vec<u8>> {
    None
}

/// Opens a file, folder or web link with its default app.
#[tauri::command]
pub fn open_path(path: String) -> Result<(), String> {
    let is_link = path.starts_with("https://") || path.starts_with("http://");
    if !is_link && !Path::new(&path).exists() {
        return Err("that file no longer exists".into());
    }
    #[cfg(windows)]
    {
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: isize,
                verb: *const u16,
                file: *const u16,
                params: *const u16,
                dir: *const u16,
                show: i32,
            ) -> isize;
        }
        let file: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        let result = unsafe {
            ShellExecuteW(
                0,
                std::ptr::null(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1, // SW_SHOWNORMAL
            )
        };
        // Values of 32 or below are ShellExecute error codes.
        if result > 32 {
            Ok(())
        } else {
            Err(format!("could not open (code {result})"))
        }
    }
    #[cfg(not(windows))]
    {
        Err("unsupported platform".into())
    }
}

/// Zips the files and folders into a new archive beside the first one.
/// Never overwrites: a number is added if the name is taken.
#[tauri::command]
pub async fn zip_files(paths: Vec<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        zip_to_sibling(&paths)
            .map(|p| p.to_string_lossy().into_owned())
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn zip_to_sibling(paths: &[PathBuf]) -> std::io::Result<PathBuf> {
    use std::io::{Error, ErrorKind};
    let first = paths
        .first()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "nothing to zip"))?;
    let dir = first
        .parent()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "no parent folder"))?;
    let stem = if paths.len() == 1 {
        first
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Archive".into())
    } else {
        "Archive".into()
    };

    let mut n = 1;
    let (target, file) = loop {
        let name = if n == 1 {
            format!("{stem}.zip")
        } else {
            format!("{stem} {n}.zip")
        };
        let target = dir.join(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(f) => break (target, f),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    };

    let result = (|| {
        let mut zip = zip::ZipWriter::new(file);
        for path in paths {
            let base = path.parent().unwrap_or(path);
            add_to_zip(&mut zip, base, path, &target)?;
        }
        zip.finish()?;
        Ok::<_, Error>(())
    })();
    if let Err(e) = result {
        // Only ever removes the half-written file created above.
        let _ = std::fs::remove_file(&target);
        return Err(e);
    }
    Ok(target)
}

fn add_to_zip(
    zip: &mut zip::ZipWriter<std::fs::File>,
    base: &Path,
    path: &Path,
    archive: &Path,
) -> std::io::Result<()> {
    if path == archive {
        return Ok(());
    }
    let name = path
        .strip_prefix(base)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let options = zip::write::SimpleFileOptions::default().large_file(true);
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() {
        zip.add_directory(name, options)?;
        for entry in std::fs::read_dir(path)? {
            add_to_zip(zip, base, &entry?.path(), archive)?;
        }
    } else if meta.is_file() {
        zip.start_file(name, options)?;
        std::io::copy(&mut std::fs::File::open(path)?, zip)?;
    }
    Ok(())
}

#[derive(Serialize, Clone)]
struct Download {
    path: String,
    name: String,
    size: u64,
}

fn is_partial(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name.starts_with('.') || name.starts_with("~$") {
        return true;
    }
    matches!(
        path.extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .as_deref(),
        Some("tmp" | "temp" | "crdownload" | "part" | "partial" | "download" | "opdownload")
    )
}

/// Emits `notch://download` when a new file in Downloads has finished
/// being written (its size has stopped changing).
pub fn spawn_download_watcher(app: AppHandle) {
    std::thread::spawn(move || {
        use notify::event::ModifyKind;
        use notify::{EventKind, Watcher};

        let Some(dir) = dirs::download_dir() else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let Ok(mut watcher) = notify::recommended_watcher(tx) else {
            return;
        };
        if watcher
            .watch(&dir, notify::RecursiveMode::NonRecursive)
            .is_err()
        {
            return;
        }

        let pending = std::sync::Arc::new(std::sync::Mutex::new(
            std::collections::HashSet::<PathBuf>::new(),
        ));
        for res in rx {
            let Ok(event) = res else { continue };
            // Browsers write to a temporary name and rename when done.
            if !matches!(
                event.kind,
                EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_))
            ) {
                continue;
            }
            for path in event.paths {
                if is_partial(&path) || !path.is_file() {
                    continue;
                }
                if !pending.lock().unwrap().insert(path.clone()) {
                    continue;
                }
                let app = app.clone();
                let pending = pending.clone();
                std::thread::spawn(move || {
                    let mut last = 0;
                    // Give up after ten minutes of continuous writing.
                    for _ in 0..600 {
                        std::thread::sleep(Duration::from_secs(1));
                        let Ok(meta) = std::fs::metadata(&path) else {
                            break;
                        };
                        if meta.len() > 0 && meta.len() == last {
                            let name = path
                                .file_name()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let _ = app.emit(
                                "notch://download",
                                Download {
                                    name: name.clone(),
                                    path: path.to_string_lossy().into_owned(),
                                    size: meta.len(),
                                },
                            );
                            crate::notify::announce(
                                &app,
                                "download",
                                name,
                                "Downloaded".into(),
                            );
                            break;
                        }
                        last = meta.len();
                    }
                    pending.lock().unwrap().remove(&path);
                });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn zips_a_folder_without_overwriting() {
        let root = std::env::temp_dir().join(format!("yado-zip-test-{}", std::process::id()));
        let folder = root.join("stuff");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.txt"), "hello").unwrap();
        let first = super::zip_to_sibling(std::slice::from_ref(&folder)).unwrap();
        let second = super::zip_to_sibling(std::slice::from_ref(&folder)).unwrap();
        assert_ne!(first, second);
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&first).unwrap()).unwrap();
        assert!(archive.by_name("stuff/a.txt").is_ok());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
