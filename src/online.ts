//! The page around the online preview: the real interface with sample data,
//! for trying the notch before installing it.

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
    el("h1", "", "Your day, one click away. Open the notch."),
    el("p", "", "Files, clipboard, tasks, focus timer, music, notes and your coding agents, at the top of Windows."),
    link("Download for Windows", `${REPO}/releases/latest`, "main"),
    link("View on GitHub", REPO),
    el("small", "", "A preview with sample data. Nothing here reads your PC."),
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
