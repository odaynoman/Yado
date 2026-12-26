<p align="center">
  <img src="docs/img/icon.png" width="96" alt="Yado Notch icon">
</p>

<h1 align="center">Yado Notch</h1>

<p align="center">
  A notch for Windows that keeps your day within reach: a shelf for files, clipboard history,<br>
  tasks, a focus timer, notes, your music, and what your coding agents are up to.
</p>

<p align="center">
  <a href="https://github.com/odaynoman/Yado/releases/latest"><img src="https://img.shields.io/badge/Download_for_Windows-3b7bff?style=for-the-badge" alt="Download for Windows"></a>
  <a href="https://odaynoman.github.io/Yado/"><img src="https://img.shields.io/badge/Try_it_in_your_browser-444?style=for-the-badge" alt="Try it in your browser"></a>
</p>

<p align="center">
  <a href="https://github.com/odaynoman/Yado/releases/latest"><img src="https://img.shields.io/github/v/release/odaynoman/Yado?label=version" alt="Latest version"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4" alt="Windows 10 and 11">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
</p>

<p align="center">
  <img src="docs/img/tour.gif" width="600" alt="A tour of Yado Notch: music, focus timer and calendar, the file tray, clipboard history, notes and coding agents">
</p>

Yado Notch sits at the top of the screen as a small black pill. Move to it and it opens. Drop
a file on it and pick it up again in another app. Get back something you copied an hour ago.
Start a focus session on a task. Move away and it folds back.

| | |
|---|---|
| **File shelf** | Drop files on the notch, drag them out where you need them |
| **Clipboard history** | Text, links, colors, images and files, searchable and pinnable |
| **Tasks** | A calendar, time estimates, and one click to start focusing |
| **Focus timer** | Scroll a ruler to set it; the time left shows on the closed pill |
| **Music** | Album art, seek and controls for whatever is playing |
| **Notes** | Checklists, lists and headings, saved as you type |
| **Coding agents** | Plan limits for Claude and Codex, and what each agent is doing |

- **Light.** A 3 MB installer, built with Rust and Tauri. No administrator prompt.
- **Private.** No account and no telemetry. Everything stays on your PC.
- **Out of the way.** Never over fullscreen apps, not in Alt+Tab, gone when you move away.

## Install

1. Download `Yado.Notch_x.x.x_x64-setup.exe` from the [latest release](https://github.com/odaynoman/Yado/releases/latest) and run it.
2. Open **Yado Notch** from the Start menu. `Ctrl` + `Alt` + `Y` opens it from anywhere.

The installer is not code-signed yet, so Windows may say "unknown publisher". Choose
**More info**, then **Run anyway**. See the [code signing policy](CODE_SIGNING_POLICY.md).

If you keep it running, a star helps other people find it.

## What it does

### Home
Now playing with album art and seek for any app that uses Windows media controls, a
focus and break timer you set by scrolling a ruler, and a calendar with the day's tasks.

<img src="docs/img/home.png" width="520" alt="Home tab">

### File shelf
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

### Coding agents
If you use them: one ring per agent from the last 30 days, with plan limits and reset times
for Claude and Codex. A ring spins while an agent works. Click a session to jump to its window.

<img src="docs/img/agents.png" width="520" alt="Agents tab">

Turn on **Settings > Connect Claude Code** and you can also answer its permission requests
from the notch, with the exact command in front of you.

<details>
<summary><b>What each agent supports, and where the numbers come from</b></summary>

| | Working or done | Needs you | Plan limits | Allow or deny |
|---|:---:|:---:|:---:|:---:|
| **Claude Code** | yes | yes | yes | yes, when connected |
| **Codex** | yes | no | yes | no |
| **OpenCode** | yes | no | no | no |
| **Cursor, Antigravity** | estimated | no | no | no |

When Claude Code asks for permission, the notch shows the exact command or edit with
**Deny** and **Allow once**. The question stays open in your terminal too, and whichever
you answer first counts. If the notch is closed, nothing changes for Claude Code. Scripts
that run `claude -p` are left alone. Questions and plans are still answered in the session.

<img src="docs/img/approve.png" width="520" alt="A permission request in the notch, with the full command and Deny and Allow once buttons">

**Limits**

- **Claude:** from the Claude desktop app's own cache on your PC, or from Claude Code
  once connected. Claude Code only reports limits for claude.ai plans (Pro, Max), not
  for API keys.
- **Codex:** from the session files Codex writes.
- **Others** do not share theirs, so you see when you last used them and no made-up
  percentage.

Yado Notch never reads sign-in tokens, passwords or conversation text.

**What "Connect Claude Code" changes.** It is off until you turn it on. It adds two entries to
`~/.claude/settings.json`: a `PermissionRequest` [hook](https://code.claude.com/docs/en/hooks)
and a status line. They run Yado Notch itself, and the two talk through files in
`%APPDATA%\com.yado.notch`, with no open port. A status line you already have keeps working. Turning the switch off, or uninstalling,
removes both.

</details>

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
src-tauri/src/claude_link.rs    limits and approvals from Claude Code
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

Activity stays on your PC. App switches and saved files are kept for 60 days, then only the
number per day. Generated folders such as `node_modules` and hidden folders are skipped.

## Contributing

Bug reports and ideas are welcome in [Issues](https://github.com/odaynoman/Yado/issues).
A screenshot and your Windows version help a lot.

## License

[MIT](LICENSE)
