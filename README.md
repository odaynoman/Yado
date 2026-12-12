<p align="center">
  <img src="docs/img/icon.png" width="96" alt="Yado Notch icon">
</p>

<h1 align="center">Yado Notch</h1>

<p align="center">
  A notch for Windows. A small island at the top of the screen that holds your files,<br>
  clipboard, music, timer, tasks and the state of your coding agents.
</p>

<p align="center">
  <img src="docs/img/tour.gif" width="600" alt="A tour of Yado Notch: Home, Agents, Sessions, File tray, Clipboard and Notes">
</p>

## Overview

Yado Notch sits at the top-center of the display as a compact black pill. Hover it and it
opens into a set of tabs. Move away and it folds back. It runs locally, has no telemetry,
and reads nothing it does not need.

| | |
|---|---|
| **Windows** | 10 and 11, 64-bit |
| **Install** | Per-user, no administrator prompt |
| **Open from anywhere** | `Ctrl` + `Alt` + `Y` |

## Features

### Home
Now playing with album art and seek for any app that uses Windows media controls, a
focus and break timer you set by scrolling a ruler, and a calendar with the day's tasks.

<img src="docs/img/home.png" width="520" alt="Home tab">

### Agents
One ring per coding agent you have used in the last 30 days (Claude, Codex, Cursor,
OpenCode, Antigravity), with its limits and when they reset. A ring spins while the
agent works and pulses amber when it needs you. Click a running session to jump to its
window.

<img src="docs/img/agents.png" width="520" alt="Agents tab with usage rings">

Claude's numbers are the ones the Claude desktop app last fetched, read from its cache
on your PC: no sign-in token and no extra network request. Codex's come from Codex.
Tools that report no limit show when you last used them, and no percentage. Yado Notch
never reads credentials or conversation text.

### File tray
Drag files or folders onto the notch, select one or several, and drag them out again.
Copy or zip a selection. New downloads land in the tray on their own.

<img src="docs/img/tray.png" width="520" alt="File tray">

### Clipboard history
Text, links, colors, screenshots and copied files. Search, filter, pin, or click to copy
again. Anything a password manager marks as private is never recorded.

<img src="docs/img/clipboard.png" width="520" alt="Clipboard history">

### Tasks
Scheduling, estimates and a start-focus button. A finished task stays on the day you
completed it, and the Done view keeps 60 days of history.

<img src="docs/img/tasks.png" width="520" alt="Tasks page">

### Notes
Several notes with search and pinning, checklists, bullet lists and headings. Type
`[] ` for a checkbox or `- ` for a bullet. Everything saves as you type.

<img src="docs/img/notes.png" width="520" alt="Notes">

### Also included
- **Alerts**: sounds for finished agents, timers and downloads, each with its own switch.
  The pill briefly rises above other windows, never over fullscreen apps.
- **Live pill**: while closed it shows the timer, the current track, finished downloads,
  charging and low battery.
- **Keep awake**: a coffee button stops the PC from sleeping.

<img src="docs/img/settings.png" width="520" alt="Settings">

## Behaving like part of the system

- **Hover.** On a clear desktop, hovering opens it. When a window covers that spot,
  push the pointer against the top edge in the middle and hold for a moment. Moving
  across or clicking the tabs of a window underneath never opens it, so closing a
  browser tab stays safe. Dragging a file to that spot does open it.
- **Show desktop.** The notch stays visible when you show the desktop, and returns to
  the background when you go back to an app.
- **No clutter.** It does not appear in Alt+Tab or the taskbar, and it starts with
  Windows (switchable in Settings).

## Install

Download `Yado Notch_x.x.x_x64-setup.exe` from [Releases](../../releases) and run it.
Then open **Yado Notch** from the Start menu.

The installer is not code-signed yet, so Windows SmartScreen may show "unknown publisher"
on a downloaded copy. Choose **More info**, then **Run anyway**.

## Build from source

Requires Node.js 18+, Rust (MSVC toolchain) and WebView2, which ships with Windows 11.

```bash
npm install
npm run dev           # interface only, in a browser, with sample data
npm run tauri dev     # run the app
npm run tauri build   # build the installer
```

## How it works

The window is a fixed, transparent canvas. A Rust daemon polls the cursor every 50 ms
and owns the state machine (`compact` and `expanded`): hover dwell, close grace,
click-through outside the island, and window order. The island itself animates inside
the canvas with CSS, so the window is never resized at runtime.

```
src-tauri/src/notch_daemon.rs   state machine, hover, click-through
src-tauri/src/windows.rs        window order, show-desktop handling
src-tauri/src/agents.rs         agent sessions and usage
src-tauri/src/claude_usage.rs   plan limits from the Claude app's cache
src-tauri/src/autostart.rs      launch at sign-in
src-tauri/src/media.rs          media controls and album art
src-tauri/src/clipboard.rs      clipboard history
src-tauri/src/files.rs          thumbnails, downloads watcher
src-tauri/src/db.rs             SQLite schema and queries
src/                            interface (TypeScript, no framework)
scripts/make-icon.py            draws the app icon
```

## Configuration

App tracking is set in `%APPDATA%\com.yado.notch\config.json` and reloads within
a couple of seconds:

```json
{
  "mode": "all",
  "apps": ["chrome.exe", "cursor.exe"],
  "watch_folders": ["D:\\projects\\app"]
}
```

- `mode`: `"all"` tracks every app, `"allowlist"` only those in `apps`.
- `watch_folders`: folders watched for saved files. Omit to watch Desktop, Documents,
  Downloads, Pictures and Videos.

## License

[MIT](LICENSE)
