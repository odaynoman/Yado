//! The notch presentation state machine.
//!
//! A single polling thread is the one authority for the main
//! window's stage (`Hidden | Compact | Expanded`), driven by the cursor
//! position with dwell/grace debounces — the model used by real notch
//! apps. It also toggles click-through so the transparent canvas never
//! swallows desktop clicks, and raises/sinks the window on transitions.
//!
//! Everything else (tray, commands) mutates [`Shared`] and calls
//! [`apply_stage`]; the daemon never guesses, it only observes.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};

use crate::windows::{self, PILL_SIZE};

/// Hover dwell before the pill expands.
const OPEN_DWELL: Duration = Duration::from_millis(120);
/// How long the pointer must rest against the screen edge to open the
/// notch while a window is over it.
const PUSH_DWELL: Duration = Duration::from_millis(200);
/// Sideways travel (physical px) that still counts as resting.
const PUSH_SLACK: i32 = 6;
/// Grace period after the cursor leaves before the panel collapses.
const CLOSE_GRACE: Duration = Duration::from_millis(300);
/// How often the pointer is read: rarely while it is far away.
const POLL_IDLE: Duration = Duration::from_millis(50);
const POLL_NEAR: Duration = Duration::from_millis(20);
/// How long the closing animation plays (styles.css) before the window
/// sinks behind the others.
const SINK_AFTER: Duration = Duration::from_millis(300);

/// Closed, but still raised while the closing animation plays.
static SETTLING: AtomicBool = AtomicBool::new(false);
/// Counts stage changes, so an older closing never sinks a newer opening.
static CHANGES: AtomicU64 = AtomicU64::new(0);
/// Whether windows hide the pill.
static UNDER: AtomicBool = AtomicBool::new(false);

/// For the interface to ask once it is listening; the first change is
/// usually announced before that.
#[tauri::command]
pub fn notch_under() -> bool {
    UNDER.load(Ordering::SeqCst)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Hidden,
    Compact,
    Expanded,
}

impl Stage {
    pub fn as_str(self) -> &'static str {
        match self {
            Stage::Hidden => "hidden",
            Stage::Compact => "compact",
            Stage::Expanded => "expanded",
        }
    }
}

/// Opening the notch from under another window, the way an auto-hidden
/// taskbar opens: the pointer pushed against the screen edge and held
/// still. Those pixels belong to the app (browser tabs live there), so
/// passing through or clicking must never open anything. Dragging a file
/// up there does open it, so it can be dropped in.
#[derive(Default)]
struct EdgePush {
    resting: Option<(Instant, i32)>,
    near: bool,
    /// The button was already down on arrival: something is being dragged.
    dragging_in: bool,
    /// A click or a window move happened here; wait until the pointer
    /// has left.
    spent: bool,
}

/// One poll of the pointer.
#[derive(Clone, Copy)]
struct Pointer {
    /// Around the notch.
    near: bool,
    /// On the top rows, in the middle.
    on_edge: bool,
    x: i32,
    button: bool,
    /// A window is being moved or resized (e.g. towards Snap Layouts).
    moving_window: bool,
}

impl EdgePush {
    /// Returns true when the notch should open.
    fn update(&mut self, p: Pointer, now: Instant) -> bool {
        if !p.near {
            *self = Self::default();
            return false;
        }
        if !self.near {
            self.near = true;
            self.dragging_in = p.button;
        }
        if !p.button {
            self.dragging_in = false;
        } else if p.moving_window || !self.dragging_in {
            self.spent = true;
        }
        if self.spent || !p.on_edge {
            self.resting = None;
            return false;
        }
        match self.resting {
            Some((since, at)) if (p.x - at).abs() <= PUSH_SLACK => {
                now.duration_since(since) >= PUSH_DWELL
            }
            _ => {
                self.resting = Some((now, p.x));
                false
            }
        }
    }
}

/// Whether the foreground app is in a window move or resize drag.
#[cfg(windows)]
fn moving_a_window() -> bool {
    #[repr(C)]
    struct GuiThreadInfo {
        size: u32,
        flags: u32,
        windows: [isize; 6],
        caret: [i32; 4],
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetGUIThreadInfo(thread: u32, info: *mut GuiThreadInfo) -> i32;
    }
    const IN_MOVE_SIZE: u32 = 0x2;
    let mut info: GuiThreadInfo = unsafe { std::mem::zeroed() };
    info.size = std::mem::size_of::<GuiThreadInfo>() as u32;
    // Thread 0 means whichever thread has the foreground window.
    unsafe { GetGUIThreadInfo(0, &mut info) != 0 && info.flags & IN_MOVE_SIZE != 0 }
}

/// State shared between the daemon, Tauri commands and the tray menu.
#[derive(Debug)]
pub struct Shared {
    pub stage: Stage,
    /// Set while transient UI (focus popover, tasks page) keeps the
    /// island expanded.
    pub pin: bool,
    /// One-shot request to collapse immediately (close button, Esc, tray).
    pub collapse_requested: bool,
    /// Live expanded-island size in logical pixels. Published by the
    /// frontend whenever the active page changes.
    pub island_w: f64,
    pub island_h: f64,
}

impl Shared {
    fn pinned(&self) -> bool {
        self.pin
    }
}

pub type SharedHandle = Arc<Mutex<Shared>>;

struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

fn contains(r: &Rect, x: i32, y: i32) -> bool {
    x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
}

fn pill_rect(win: &tauri::WebviewWindow) -> Option<Rect> {
    let pos = win.outer_position().ok()?;
    let size = win.outer_size().ok()?;
    let scale = win.primary_monitor().ok().flatten()?.scale_factor();
    let w = (PILL_SIZE.0 * scale).round() as i32;
    let h = (PILL_SIZE.1 * scale).round() as i32;
    Some(Rect {
        x: pos.x + ((size.width as i32 - w) / 2),
        y: pos.y,
        w,
        h,
    })
}

fn canvas_rect(win: &tauri::WebviewWindow) -> Option<Rect> {
    let pos = win.outer_position().ok()?;
    let size = win.outer_size().ok()?;
    Some(Rect {
        x: pos.x,
        y: pos.y,
        w: size.width as i32,
        h: size.height as i32,
    })
}

/// The expanded island's physical rect: horizontally centered in the
/// canvas, using the live size published by the frontend.
fn expanded_island_rect(win: &tauri::WebviewWindow, w: f64, h: f64) -> Option<Rect> {
    let canvas = canvas_rect(win)?;
    let scale = win.primary_monitor().ok().flatten()?.scale_factor();
    let w = (w * scale).round() as i32;
    let h = (h * scale).round() as i32;
    Some(Rect {
        x: canvas.x + ((canvas.w - w) / 2),
        y: canvas.y,
        w,
        h,
    })
}

/// Applies a stage transition: notifies the webview and re-positions the
/// window in the z-order (raised while expanded, sunk otherwise).
pub fn apply_stage(app: &AppHandle, stage: Stage) {
    let _ = app.emit_to(
        "main",
        "notch://stage",
        json!({ "stage": stage.as_str() }),
    );
    #[cfg(windows)]
    if let Some(win) = app.get_webview_window("main") {
        if let Ok(hwnd) = win.hwnd() {
            let hwnd = hwnd.0 as isize;
            let change = CHANGES.fetch_add(1, Ordering::SeqCst) + 1;
            if stage == Stage::Compact {
                SETTLING.store(true, Ordering::SeqCst);
                std::thread::spawn(move || {
                    std::thread::sleep(SINK_AFTER);
                    if CHANGES.load(Ordering::SeqCst) == change {
                        windows::z_order::set_z_order(hwnd, true);
                        SETTLING.store(false, Ordering::SeqCst);
                    }
                });
            } else {
                SETTLING.store(false, Ordering::SeqCst);
                windows::z_order::set_z_order(hwnd, stage != Stage::Expanded);
            }
        }
    }
}

/// Immediately expands the island (pill click affordance).
pub fn expand_now(shared: &SharedHandle, app: &AppHandle) {
    let mut s = match shared.lock() {
        Ok(s) => s,
        Err(_) => return,
    };
    if s.stage == Stage::Hidden {
        return;
    }
    s.stage = Stage::Expanded;
    drop(s);
    apply_stage(app, Stage::Expanded);
}

/// Immediately collapses the island (close button, Esc).
pub fn collapse_now(shared: &SharedHandle, app: &AppHandle) {
    {
        let mut s = match shared.lock() {
            Ok(s) => s,
            Err(_) => return,
        };
        if s.stage == Stage::Hidden {
            return;
        }
        s.stage = Stage::Compact;
        // The cursor is usually still over the canvas here; block the
        // hover-dwell until it leaves the pill, or the panel would
        // instantly re-expand and the close button would look broken.
        s.collapse_requested = true;
    }
    apply_stage(app, Stage::Compact);
}

/// What the pointer buttons are doing, asked without any event hook.
struct Buttons {
    /// Any button pressed now (or, on Windows, clicked since last asked).
    any: bool,
    left: bool,
}

#[cfg(windows)]
fn buttons() -> Buttons {
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(vkey: i32) -> i16;
    }
    const VK_LBUTTON: i32 = 0x01;
    const VK_RBUTTON: i32 = 0x02;
    const VK_MBUTTON: i32 = 0x04;
    let any = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
        .iter()
        .any(|&key| unsafe { GetAsyncKeyState(key) } != 0);
    let left = (unsafe { GetAsyncKeyState(VK_LBUTTON) } as u16) & 0x8000 != 0;
    Buttons { any, left }
}

#[cfg(target_os = "macos")]
fn buttons() -> Buttons {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        // Reading button state needs no Input Monitoring permission.
        fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    }
    const COMBINED_SESSION: i32 = 0;
    let down = |button| unsafe { CGEventSourceButtonState(COMBINED_SESSION, button) };
    let left = down(0);
    Buttons {
        any: left || down(1) || down(2),
        left,
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn buttons() -> Buttons {
    Buttons {
        any: false,
        left: false,
    }
}

pub fn spawn(app: AppHandle, shared: SharedHandle) {
    std::thread::spawn(move || {
        let mut dwell_since: Option<Instant> = None;
        let mut outside_since: Option<Instant> = None;
        let mut block_dwell = false;
        let mut block_since: Option<Instant> = None;
        let mut ignore = true;
        let mut prev_left_down = false;
        let mut push = EdgePush::default();
        let mut poll = POLL_IDLE;
        #[cfg(windows)]
        let mut under_checked = Instant::now();
        // Lifted above the desktop layer while the desktop is shown.
        #[cfg(windows)]
        let mut lifted = false;

        loop {
            std::thread::sleep(poll);

            let (stage, pinned, collapse_requested, island_w, island_h) = {
                let s = match shared.lock() {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                (s.stage, s.pinned(), s.collapse_requested, s.island_w, s.island_h)
            };
            if stage == Stage::Hidden {
                dwell_since = None;
                outside_since = None;
                continue;
            }

            let Some(win) = app.get_webview_window("main") else {
                continue;
            };
            let Some(pill) = pill_rect(&win) else {
                continue;
            };
            let Some(island) = expanded_island_rect(&win, island_w, island_h) else {
                continue;
            };
            let Ok(cursor) = app.cursor_position() else {
                continue;
            };
            let (cx, cy) = (cursor.x.round() as i32, cursor.y.round() as i32);

            let over_island = contains(&island, cx, cy);
            let over_pill = contains(&pill, cx, cy);
            #[cfg(windows)]
            let our_hwnd = win.hwnd().map(|h| h.0 as isize).unwrap_or(0);

            // Hover zones (compact):
            // - pill exposed -> the pill + a small margin triggers
            // - pill covered -> only a small strip at the very top-center
            let scale = win
                .primary_monitor()
                .ok()
                .flatten()
                .map(|m| m.scale_factor())
                .unwrap_or(1.0);
            let hover_margin = (20.0_f64 * scale).round() as i32;
            let hover_zone = Rect {
                x: pill.x - hover_margin,
                y: pill.y,
                w: pill.w + hover_margin * 2,
                h: pill.h + hover_margin,
            };
            let over_hover_zone = contains(&hover_zone, cx, cy);
            let settling = SETTLING.load(Ordering::SeqCst);
            let close_by = Rect {
                x: pill.x - pill.w / 2,
                y: pill.y,
                w: pill.w * 2,
                h: pill.h * 4,
            };
            poll = if stage == Stage::Expanded || settling || contains(&close_by, cx, cy) {
                POLL_NEAR
            } else {
                POLL_IDLE
            };

            // While windows hide the pill, the interface keeps it tucked
            // above the screen edge: it then glides in when it opens, and
            // back out when it closes, instead of popping.
            #[cfg(windows)]
            if stage == Stage::Compact
                && (settling || under_checked.elapsed() >= Duration::from_millis(150))
            {
                under_checked = Instant::now();
                let hidden = |x: i32| {
                    let y = pill.y + pill.h / 2;
                    if settling {
                        windows::z_order::window_under(x, y, our_hwnd)
                    } else {
                        windows::z_order::window_above(x, y, our_hwnd)
                    }
                };
                let now_under = hidden(pill.x + 4)
                    && hidden(pill.x + pill.w / 2)
                    && hidden(pill.x + pill.w - 4);
                if UNDER.swap(now_under, Ordering::SeqCst) != now_under {
                    let _ = app.emit_to("main", "notch://under", now_under);
                }
            }

            // Any app window over this spot, not only a fullscreen one.
            #[cfg(windows)]
            let covered =
                over_hover_zone && windows::z_order::window_above(cx, cy, our_hwnd);
            // On a Mac the notch sits in the menu-bar strip, above the menu
            // bar, where no app window can be.
            #[cfg(not(windows))]
            let covered = false;
            let band_w = (150.0_f64 * scale).round() as i32;
            let band_x = pill.x + (pill.w - band_w) / 2;
            // The top two rows: only reached by pushing against the edge.
            let on_edge = cx >= band_x && cx < band_x + band_w && cy >= pill.y && cy < pill.y + 2;
            // Pressed now, or clicked since the last poll.
            let Buttons {
                any: button,
                left: left_down,
            } = buttons();

            // Global left-click edge: pressing outside the expanded island
            // dismisses it (same contract as the pill), routed through the
            // frontend when transient UI is pinned.
            let pressed_outside = left_down && !prev_left_down && stage == Stage::Expanded && !over_island;
            prev_left_down = left_down;
            if pressed_outside {
                if pinned {
                    let _ = app.emit_to("main", "notch://outside", ());
                } else {
                    if let Ok(mut s) = shared.lock() {
                        s.stage = Stage::Compact;
                        s.collapse_requested = true;
                    }
                    apply_stage(&app, Stage::Compact);
                    dwell_since = None;
                    outside_since = None;
                    block_dwell = true;
                    block_since = Some(Instant::now());
                    continue;
                }
            }

            // Dwell re-arm: after any collapse, hover is blocked briefly
            // (2 s timeout) so the close action doesn't instantly re-expand.
            let block = block_dwell || collapse_requested || settling;
            if block_dwell {
                if let Some(armed_at) = block_since {
                    if armed_at.elapsed() >= Duration::from_secs(2) {
                        block_dwell = false;
                        block_since = None;
                    }
                } else {
                    block_dwell = false;
                }
            }

            let mut next = stage;
            match stage {
                Stage::Compact => {
                    let pointer = Pointer {
                        near: over_hover_zone,
                        on_edge,
                        x: cx,
                        button,
                        #[cfg(windows)]
                        moving_window: button && over_hover_zone && moving_a_window(),
                        #[cfg(not(windows))]
                        moving_window: false,
                    };
                    let pushed = push.update(pointer, Instant::now());
                    if covered {
                        // A window is on top: only a deliberate edge push.
                        dwell_since = None;
                        if pushed && !block {
                            next = Stage::Expanded;
                        }
                    } else if over_hover_zone && !block {
                        // Nothing in the way: plain hover.
                        let since = *dwell_since.get_or_insert(Instant::now());
                        if since.elapsed() >= OPEN_DWELL {
                            next = Stage::Expanded;
                        }
                    } else {
                        dwell_since = None;
                    }
                }
                Stage::Expanded => {
                    if over_island {
                        outside_since = None;
                    } else if !pinned {
                        let since = *outside_since.get_or_insert(Instant::now());
                        if since.elapsed() >= CLOSE_GRACE {
                            next = Stage::Compact;
                        }
                    }
                }
                Stage::Hidden => {}
            }

            if collapse_requested || next != stage {
                if let Ok(mut s) = shared.lock() {
                    s.collapse_requested = false;
                    s.stage = next;
                }
                if next != stage {
                    apply_stage(&app, next);
                }
                dwell_since = None;
                outside_since = None;
            }

            // Click-through: only the visible island receives the pointer.
            // A covered pill stays click-through so clicks reach the app
            // beneath (its tab bar lives under these very pixels).
            let want_ignore = if next == Stage::Expanded {
                !over_island
            } else {
                settling || covered || !over_pill
            };
            if want_ignore != ignore
                && win.set_ignore_cursor_events(want_ignore).is_ok()
            {
                ignore = want_ignore;
            }
            #[cfg(windows)]
            windows::z_order::ensure_tool_window(our_hwnd);

            // "Show desktop" lifts the desktop over every window, ours
            // included. Rise just above it, and sink again once a real
            // app takes the focus.
            #[cfg(windows)]
            if stage == Stage::Compact && next == Stage::Compact && !settling {
                use windows::z_order;
                // The desktop only climbs above us for "show desktop",
                // whatever has the focus at that moment.
                if !lifted && z_order::desktop_above(our_hwnd) {
                    z_order::set_z_order(our_hwnd, false);
                    lifted = true;
                } else if lifted && z_order::app_focused(our_hwnd) {
                    z_order::set_z_order(our_hwnd, true);
                    lifted = false;
                }
            } else {
                lifted = false;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds one poll every 50 ms and reports whether the notch opened.
    fn run(push: &mut EdgePush, start: Instant, steps: &[Pointer]) -> bool {
        steps
            .iter()
            .enumerate()
            .any(|(i, &p)| push.update(p, start + POLL_IDLE * i as u32))
    }

    const AWAY: Pointer = Pointer {
        near: false,
        on_edge: false,
        x: 0,
        button: false,
        moving_window: false,
    };
    const TAB: Pointer = Pointer {
        near: true,
        x: 500,
        ..AWAY
    };
    const EDGE: Pointer = Pointer {
        on_edge: true,
        ..TAB
    };
    const CLICK: Pointer = Pointer {
        button: true,
        ..EDGE
    };

    #[test]
    fn resting_on_a_tab_never_opens() {
        assert!(!run(&mut EdgePush::default(), Instant::now(), &[TAB; 40]));
    }

    #[test]
    fn pushing_against_the_edge_and_holding_opens() {
        assert!(run(&mut EdgePush::default(), Instant::now(), &[EDGE; 10]));
        // A brief touch is not enough.
        assert!(!run(&mut EdgePush::default(), Instant::now(), &[EDGE; 3]));
    }

    #[test]
    fn a_click_cancels_until_the_pointer_leaves() {
        let mut push = EdgePush::default();
        let start = Instant::now();
        let mut steps = vec![EDGE, EDGE, CLICK];
        steps.extend([TAB; 3]);
        steps.extend([EDGE; 20]);
        assert!(!run(&mut push, start, &steps));
        assert!(!run(&mut push, start, &[AWAY]));
        assert!(run(&mut push, start, &[EDGE; 10]));
    }

    #[test]
    fn dragging_a_file_to_the_edge_opens() {
        let mut steps = vec![Pointer { button: true, ..TAB }];
        steps.extend([CLICK; 10]);
        assert!(run(&mut EdgePush::default(), Instant::now(), &steps));
    }

    #[test]
    fn moving_a_window_to_the_edge_does_not_open() {
        let moving = Pointer {
            moving_window: true,
            ..CLICK
        };
        assert!(!run(&mut EdgePush::default(), Instant::now(), &[moving; 20]));
    }

    #[test]
    fn sliding_along_the_edge_does_not_open() {
        let steps: Vec<_> = (0..30)
            .map(|i| Pointer {
                x: 400 + i * 12,
                ..EDGE
            })
            .collect();
        assert!(!run(&mut EdgePush::default(), Instant::now(), &steps));
    }
}
