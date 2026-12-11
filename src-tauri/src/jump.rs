//! Brings the app behind an agent session to the front.
//!
//! A session only tells us its process id, so we walk up the process tree
//! until something owns a window: the terminal or editor it runs in.

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;

    #[repr(C)]
    struct ProcessEntry {
        size: u32,
        usage: u32,
        pid: u32,
        heap: usize,
        module: u32,
        threads: u32,
        parent: u32,
        priority: i32,
        flags: u32,
        exe: [u16; 260],
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
        fn Process32FirstW(snapshot: isize, entry: *mut ProcessEntry) -> i32;
        fn Process32NextW(snapshot: isize, entry: *mut ProcessEntry) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(callback: extern "system" fn(isize, isize) -> i32, data: isize) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
        fn ShowWindow(hwnd: isize, command: i32) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn GetWindowTextLengthW(hwnd: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    }

    /// pid -> (parent pid, lower-case exe name)
    fn processes() -> HashMap<u32, (u32, String)> {
        let mut found = HashMap::new();
        unsafe {
            const PROCESSES: u32 = 2;
            let snapshot = CreateToolhelp32Snapshot(PROCESSES, 0);
            if snapshot == -1 {
                return found;
            }
            let mut e: ProcessEntry = std::mem::zeroed();
            e.size = std::mem::size_of::<ProcessEntry>() as u32;
            let mut more = Process32FirstW(snapshot, &mut e);
            while more != 0 {
                let len = e.exe.iter().position(|&c| c == 0).unwrap_or(e.exe.len());
                let name = String::from_utf16_lossy(&e.exe[..len]).to_lowercase();
                found.insert(e.pid, (e.parent, name));
                more = Process32NextW(snapshot, &mut e);
            }
            CloseHandle(snapshot);
        }
        found
    }

    extern "system" fn collect(hwnd: isize, data: isize) -> i32 {
        unsafe {
            if IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, &mut pid);
                (*(data as *mut Vec<(u32, isize)>)).push((pid, hwnd));
            }
        }
        1
    }

    /// Tries `pid` and its ancestors, then any process called `exe`.
    pub fn raise(pid: Option<u32>, exe: Option<&str>) -> bool {
        let processes = processes();
        let mut windows: Vec<(u32, isize)> = Vec::new();
        unsafe {
            EnumWindows(collect, &mut windows as *mut _ as isize);
        }
        let window_of = |id: u32| windows.iter().find(|(p, _)| *p == id).map(|(_, h)| *h);

        let mut target = None;
        let mut next = pid;
        for _ in 0..8 {
            let Some(id) = next else { break };
            let Some((parent, name)) = processes.get(&id) else {
                break;
            };
            // Past the shell there is only the desktop itself.
            if name == "explorer.exe" {
                break;
            }
            target = window_of(id);
            if target.is_some() {
                break;
            }
            next = Some(*parent);
        }
        if target.is_none() {
            if let Some(exe) = exe {
                target = processes
                    .iter()
                    .filter(|(_, (_, name))| name == exe)
                    .find_map(|(id, _)| window_of(*id));
            }
        }
        let Some(hwnd) = target else { return false };
        unsafe {
            const RESTORE: i32 = 9;
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, RESTORE);
            }
            SetForegroundWindow(hwnd) != 0
        }
    }
}

/// Returns false when no window could be found for the session.
#[tauri::command]
pub fn focus_agent(tool: String, pid: Option<u32>) -> bool {
    let exe = match tool.as_str() {
        "cursor" => Some("cursor.exe"),
        "antigravity" => Some("antigravity.exe"),
        "opencode" => Some("opencode.exe"),
        _ => None,
    };
    #[cfg(windows)]
    return imp::raise(pid, exe);
    #[cfg(not(windows))]
    {
        let _ = (pid, exe);
        false
    }
}
