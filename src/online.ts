//! The page around the online preview: the real interface with sample data,
//! for trying the notch before installing it.

import { emit } from "@tauri-apps/api/event";
import { droppedSizes, host } from "./devMock";
import { el } from "./util";

const REPO = "https://github.com/odaynoman/Yado";

const CSS = `
  html, body { height: 100%; background: #e9e7e2; }
  .online { position: fixed; inset: auto 0 9vh; text-align: center; color: #444; padding: 0 20px; }
  .online h1 { font-size: 30px; line-height: 1.15; letter-spacing: -0.6px; color: #111; }
  .online p { margin: 10px 0 18px; font-size: 14.5px; }
  .online a { display: inline-block; margin: 0 5px 6px; padding: 9px 18px; border-radius: 99px;
    font-size: 14px; font-weight: 600; text-decoration: none; color: #111; background: #d9d6cf; }
  .online a.main { color: #fff; background: #111; }
  .online small { display: block; margin-top: 10px; font-size: 12px; color: #716e67; }
`;

export function setup(): void {
  // Starts closed, the way it sits on a desktop.
  history.replaceState(null, "", "?live&busy&closed");
  const style = el("style", "");
  style.textContent = CSS;
  document.head.append(style);

  const link = (text: string, href: string, className = ""): HTMLElement => {
    const a = el("a", className, text);
    a.setAttribute("href", href);
    return a;
  };
  const box = el("section", "online");
  box.append(
    el("h1", "", matchMedia("(hover: none)").matches ? "Tap the notch to open it." : "Move to the notch to open it."),
    el("p", "", "Files, clipboard, tasks, focus timer, music, notes and your coding agents, at the top of Windows."),
    link("Download for Windows", `${REPO}/releases/latest`, "main"),
    link("View on GitHub", REPO),
    el("small", "", "A preview with sample data. Try adding a task or dropping a file on the notch. Nothing leaves your browser."),
  );
  document.body.append(box);

  // The open notch is 580 wide; on a phone it shrinks to fit.
  const canvas = document.querySelector<HTMLElement>(".canvas")!;
  const fit = (): void => {
    canvas.style.width = `${Math.max(600, window.innerWidth)}px`;
    canvas.style.zoom = String(Math.min(1, window.innerWidth / 600));
  };
  fit();
  window.addEventListener("resize", fit);
}

/** The same waits as the app's own hover loop (notch_daemon.rs). */
const OPEN_DWELL = 180;
const CLOSE_GRACE = 400;
const REOPEN_BLOCK = 2000;

/** Plays the part of the app's backend: opens on hover, closes on leaving. */
export function run(): void {
  let over = false;
  let dwell = 0;
  let grace = 0;
  let blockedUntil = 0;

  const zoom = (): number => Math.min(1, window.innerWidth / 600);
  const inside = (x: number, y: number): boolean =>
    Math.abs(x - window.innerWidth / 2) <= (host.width * zoom()) / 2 && y <= host.height * zoom();
  const stage = (next: "compact" | "expanded"): void => {
    host.stage = next;
    void emit("notch://stage", { stage: next });
  };

  const moved = (now: boolean): void => {
    if (now !== over) {
      over = now;
      clearTimeout(dwell);
      clearTimeout(grace);
      dwell = grace = 0;
    }
    if (host.stage === "compact") {
      if (over && !dwell) {
        // Just closed: wait a little, so closing does not reopen it.
        const wait = Math.max(OPEN_DWELL, blockedUntil - Date.now());
        dwell = window.setTimeout(() => {
          dwell = 0;
          if (over && host.stage === "compact") stage("expanded");
        }, wait);
      }
    } else if (!over && !grace) {
      grace = window.setTimeout(() => {
        grace = 0;
        if (over || host.stage === "compact") return;
        // Typing or an open page holds it; look again shortly.
        if (host.pin) moved(false);
        else stage("compact");
      }, CLOSE_GRACE);
    }
  };

  document.addEventListener("pointermove", (e) => {
    // A finger has no hover: the notch opens on a tap.
    if (e.pointerType !== "touch") moved(inside(e.clientX, e.clientY));
  });
  // Past the top of the page is where the screen would end.
  document.documentElement.addEventListener("pointerleave", (e) => {
    if (e.pointerType !== "touch") moved(e.clientY <= 0 && inside(e.clientX, 0));
  });
  document.addEventListener(
    "pointerdown",
    (e) => {
      if (host.stage === "compact" || inside(e.clientX, e.clientY)) return;
      if (host.pin) void emit("notch://outside");
      else {
        blockedUntil = Date.now() + REOPEN_BLOCK;
        stage("compact");
      }
    },
    true,
  );
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") blockedUntil = Date.now() + REOPEN_BLOCK;
    if (e.ctrlKey && e.altKey && e.code === "KeyY") {
      e.preventDefault();
      void emit("notch://shortcut");
    }
  }, true);

  // Files dragged onto the notch. Only their names and sizes are read.
  let dragging = false;
  const drag = (type: string, paths: string[] = []): void =>
    void emit(`tauri://drag-${type}`, { paths, position: { x: 0, y: 0 } });
  document.addEventListener("dragover", (e) => {
    if (!e.dataTransfer?.types.includes("Files")) return;
    e.preventDefault();
    const on = inside(e.clientX, e.clientY);
    e.dataTransfer.dropEffect = on ? "copy" : "none";
    if (on !== dragging) drag((dragging = on) ? "enter" : "leave");
  });
  document.addEventListener("drop", (e) => {
    e.preventDefault();
    if (!dragging) return;
    dragging = false;
    const files = [...(e.dataTransfer?.files ?? [])];
    files.forEach((f) => droppedSizes.set(f.name, f.size));
    drag("drop", files.map((f) => f.name));
  });
}
