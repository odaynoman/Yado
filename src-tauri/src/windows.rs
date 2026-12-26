//! Window geometry and z-order primitives.
//!
//! The main window is a *fixed canvas*: it is never resized at runtime.
//! The visible island (pill -> dashboard -> tasks) animates inside it,
//! while [`crate::notch_daemon`] owns stage transitions, click-through
//! and z-order. Placement helpers here only run once at startup.

use tauri::{LogicalSize, PhysicalPosition, WebviewWindow};

/// Main window: a static transparent canvas covering the maximum
/// expansion area of the island (the tasks page is the largest stage).
pub const CANVAS_SIZE: (f64, f64) = (600.0, 464.0);
/// Compact island (the notch pill) rendered inside the canvas.
pub const PILL_SIZE: (f64, f64) = (340.0, 44.0);
/// Dashboard island (default expanded stage).
pub const ISLAND_DASHBOARD_SIZE: (f64, f64) = (474.0, 312.0);

#[cfg(windows)]
pub mod z_order {
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
    const WS_EX_APPWINDOW: isize = 0x0004_0000;
    const SW_HIDE: i32 = 0;
    const SW_SHOWNA: i32 = 8;
    const SWP_FLAGS: u32 = 0x0001 | 0x0002 | 0x0010 | 0x0200; // NOSIZE|NOMOVE|NOACTIVATE|NOOWNERZORDER
    const HWND_BOTTOM: isize = 1;
    const HWND_TOPMOST: isize = -1;

    #[link(name = "user32")]
    extern "system" {
        fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
        fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        fn SetWindowPos(
            hwnd: isize,
            after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
    }

    /// Makes the window skip the taskbar and lose its taskbar button.
    /// Tauri's `skipTaskbar` alone is unreliable for transparent windows,
    /// so the extended styles are enforced directly.
    pub fn force_skip_taskbar(hwnd: isize) {
        unsafe {
            let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                (cur & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW,
            );
            ShowWindow(hwnd, SW_HIDE);
            ShowWindow(hwnd, SW_SHOWNA);
        }
    }

    /// Keeps the window out of Alt+Tab and the "Apps" list. Tao rewrites
    /// the extended style whenever click-through changes, which drops the
    /// flag, so this runs after every change. Cheap when nothing is wrong.
    pub fn ensure_tool_window(hwnd: isize) {
        unsafe {
            let cur = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let wanted = (cur & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW;
            if wanted != cur {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted);
            }
        }
    }

    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> isize;
        fn GetTopWindow(h: isize) -> isize;
        fn GetWindow(h: isize, cmd: u32) -> isize;
        fn GetForegroundWindow() -> isize;
        fn GetClassNameW(h: isize, buf: *mut u16, max: i32) -> i32;
        fn IsWindowVisible(h: isize) -> i32;
        fn GetWindowLongW(h: isize, index: i32) -> i32;
    }

    fn class_of(h: isize) -> String {
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    /// True once a real app window has the focus: visible, not a utility
    /// window, not part of the shell, and not us.
    pub fn app_focused(our: isize) -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            if fg == 0 || fg == our || IsWindowVisible(fg) == 0 {
                return false;
            }
            if GetWindowLongW(fg, GWL_EXSTYLE) & WS_EX_TOOLWINDOW as i32 != 0 {
                return false;
            }
            let class = class_of(fg);
            !(class.starts_with("Shell_")
                || class.contains("Xaml")
                || class.contains("Search")
                || matches!(class.as_str(), "Progman" | "WorkerW" | "Windows.UI.Core.CoreWindow"))
        }
    }

    /// Whether the desktop window has been lifted above us, as "show
    /// desktop" does to everything.
    pub fn desktop_above(our: isize) -> bool {
        const GW_HWNDNEXT: u32 = 2;
        unsafe {
            let desktop = FindWindowW(
                "Progman\0".encode_utf16().collect::<Vec<_>>().as_ptr(),
                std::ptr::null(),
            );
            let mut cur = GetTopWindow(0);
            while cur != 0 {
                if cur == our {
                    return false;
                }
                if cur == desktop {
                    return true;
                }
                cur = GetWindow(cur, GW_HWNDNEXT);
            }
        }
        false
    }

    /// Keeps the notch drawn while the taskbar's corner is hovered, which
    /// otherwise turns every window into an outline ("peek at desktop").
    pub fn stay_on_peek(hwnd: isize) {
        #[link(name = "dwmapi")]
        extern "system" {
            fn DwmSetWindowAttribute(h: isize, attr: u32, value: *const i32, size: u32) -> i32;
        }
        const DWMWA_EXCLUDED_FROM_PEEK: u32 = 12;
        let yes: i32 = 1;
        unsafe {
            DwmSetWindowAttribute(hwnd, DWMWA_EXCLUDED_FROM_PEEK, &yes, 4);
        }
    }

    /// Temporarily floats the window above everything (used to show an
    /// alert), or returns it to normal ordering.
    pub fn set_topmost(hwnd: isize, on: bool) {
        const HWND_TOPMOST: isize = -1;
        const HWND_NOTOPMOST: isize = -2;
        unsafe {
            SetWindowPos(
                hwnd,
                if on { HWND_TOPMOST } else { HWND_NOTOPMOST },
                0,
                0,
                0,
                0,
                SWP_FLAGS,
            );
        }
    }

    /// The window that had the keyboard before the shortcut took it.
    static PREVIOUS_FOCUS: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

    #[link(name = "user32")]
    extern "system" {
        #[link_name = "GetForegroundWindow"]
        fn focused_window() -> isize;
        #[link_name = "SetForegroundWindow"]
        fn focus_window(hwnd: isize) -> i32;
    }

    /// Call just before taking the keyboard.
    pub fn remember_focus(ours: isize) {
        let current = unsafe { focused_window() };
        if current != 0 && current != ours {
            PREVIOUS_FOCUS.store(current, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Gives the keyboard back when the notch closes, unless the user has
    /// already moved to something else.
    pub fn return_focus(ours: isize) {
        let previous = PREVIOUS_FOCUS.swap(0, std::sync::atomic::Ordering::SeqCst);
        if previous != 0 && unsafe { focused_window() } == ours {
            unsafe {
                focus_window(previous);
            }
        }
    }

    /// Raised when the island is expanded so the panel is usable; sunk to
    /// the desktop layer otherwise (classic desktop-widget behavior).
    pub fn set_z_order(hwnd: isize, to_bottom: bool) {
        unsafe {
            SetWindowPos(
                hwnd,
                // Windows ignores HWND_TOP from an app that does not have
                // the focus, which left the raised notch behind other
                // windows. Topmost is honoured, and going to the bottom
                // drops it again.
                if to_bottom { HWND_BOTTOM } else { HWND_TOPMOST },
                0,
                0,
                0,
                0,
                SWP_FLAGS,
            );
        }
    }

    /// Whether any app window sits over this point, above the notch.
    pub fn window_above(x: i32, y: i32, our: isize) -> bool {
        window_at(x, y, our, true)
    }

    /// The same, for while the notch is raised: whether an app window would
    /// cover this point once it sinks back.
    pub fn window_under(x: i32, y: i32, our: isize) -> bool {
        window_at(x, y, our, false)
    }

    fn window_at(x: i32, y: i32, our: isize, only_above: bool) -> bool {
        #[repr(C)]
        #[derive(Default)]
        struct Rect {
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
        }

        #[link(name = "user32")]
        extern "system" {
            fn GetTopWindow(h: isize) -> isize;
            fn GetWindow(h: isize, cmd: u32) -> isize;
            fn IsWindowVisible(h: isize) -> i32;
            fn IsIconic(h: isize) -> i32;
            fn GetWindowRect(h: isize, rect: *mut Rect) -> i32;
            fn GetClassNameW(h: isize, buf: *mut u16, max: i32) -> i32;
        }

        #[link(name = "dwmapi")]
        extern "system" {
            fn DwmGetWindowAttribute(h: isize, attr: u32, val: *mut u32, size: u32) -> i32;
        }

        const GW_HWNDNEXT: u32 = 2;
        const TRANSPARENT: isize = 0x20;
        const CLOAKED: u32 = 14;

        let covers = |h: isize| unsafe {
            if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
                return false;
            }
            // Click-through windows are not in the way, nor are utility
            // overlays (NVIDIA's covers the whole screen, invisibly).
            if GetWindowLongPtrW(h, GWL_EXSTYLE) & (TRANSPARENT | WS_EX_TOOLWINDOW) != 0 {
                return false;
            }
            let mut r = Rect::default();
            if GetWindowRect(h, &mut r) == 0
                || x < r.left
                || x >= r.right
                || y < r.top
                || y >= r.bottom
            {
                return false;
            }
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(h, CLOAKED, &mut cloaked, 4) == 0 && cloaked != 0 {
                return false;
            }
            let mut class = [0u16; 16];
            let n = GetClassNameW(h, class.as_mut_ptr(), class.len() as i32).max(0);
            !matches!(
                String::from_utf16_lossy(&class[..n as usize]).as_str(),
                "Progman" | "WorkerW"
            )
        };

        unsafe {
            let desktop = FindWindowW(
                "Progman\0".encode_utf16().collect::<Vec<_>>().as_ptr(),
                std::ptr::null(),
            );
            let mut cur = GetTopWindow(0);
            while cur != 0 {
                // Below the desktop nothing shows ("show desktop").
                if cur == desktop || (cur == our && only_above) {
                    return false;
                }
                if cur != our && covers(cur) {
                    return true;
                }
                cur = GetWindow(cur, GW_HWNDNEXT);
            }
        }
        false
    }
}

#[cfg(target_os = "macos")]
pub mod mac {
    use std::ffi::{c_char, c_void};

    #[link(name = "objc")]
    extern "C" {
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
    }

    /// Puts the window above the menu bar, on every Space, and out of
    /// window cycling. Must run on the main thread.
    pub fn float_over_menu_bar(window: *mut c_void) {
        /// NSStatusWindowLevel: one above the menu bar.
        const LEVEL: isize = 25;
        /// canJoinAllSpaces | stationary | ignoresCycle
        const BEHAVIOR: isize = 1 | (1 << 4) | (1 << 6);
        // SAFETY: both messages take one integer-sized argument and return
        // nothing, and `window` is the live NSWindow of the main window.
        unsafe {
            let send: unsafe extern "C" fn(*mut c_void, *const c_void, isize) =
                std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            send(window, sel_registerName(c"setLevel:".as_ptr()), LEVEL);
            send(
                window,
                sel_registerName(c"setCollectionBehavior:".as_ptr()),
                BEHAVIOR,
            );
        }
    }
}

/// Centers the canvas horizontally at the very top of the primary monitor
/// (the "notch" position) and pins its logical size.
pub fn place_main(win: &WebviewWindow) {
    let Ok(Some(monitor)) = win.primary_monitor() else {
        return;
    };
    let scale = monitor.scale_factor();
    let width = (CANVAS_SIZE.0 * scale).round() as i32;
    let x = ((monitor.size().width as f64 - width as f64) / 2.0).round() as i32;
    let _ = win.set_size(LogicalSize::new(CANVAS_SIZE.0, CANVAS_SIZE.1));
    let _ = win.set_position(PhysicalPosition::new(x, 0));
}
