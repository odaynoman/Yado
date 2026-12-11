//! Now Playing: whatever app owns the Windows media session.

import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { icon } from "./icons";
import { setMediaActivity } from "./pill";
import { $ } from "./util";

export interface MediaInfo {
  title: string;
  artist: string;
  app: string;
  playing: boolean;
  positionSec: number;
  durationSec: number;
}

let info: MediaInfo | null = null;
let art: string | null = null;
let scrubbing = false;
/** When `info.positionSec` was last true; playback is extrapolated. */
let positionAt = 0;

function fmt(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

function position(): number {
  if (!info) return 0;
  const drift = info.playing ? (Date.now() - positionAt) / 1000 : 0;
  return Math.min(info.positionSec + drift, info.durationSec);
}

function renderProgress(): void {
  if (!info || scrubbing) return;
  const slider = $<HTMLInputElement>("media-seek");
  const pos = position();
  slider.max = String(Math.floor(info.durationSec));
  slider.value = String(Math.floor(pos));
  slider.style.setProperty("--p", `${info.durationSec ? (pos / info.durationSec) * 100 : 0}%`);
  $("media-pos").textContent = fmt(pos);
  $("media-dur").textContent = fmt(info.durationSec);
}

function render(): void {
  $("media-empty").hidden = info !== null;
  $("media-body").hidden = info === null;
  setMediaActivity(info ? { title: info.title, playing: info.playing, art } : null);
  if (!info) return;

  $("media-title").textContent = info.title || "Unknown track";
  $("media-artist").textContent = info.artist || info.app;
  const cover = $("media-art");
  cover.style.backgroundImage = art ? `url("${art}")` : "";
  cover.innerHTML = art ? "" : icon("music", 20);
  $("media-toggle").innerHTML = icon(info.playing ? "pause" : "play", 20);
  renderProgress();
}

function apply(next: MediaInfo | null): void {
  info = next;
  positionAt = Date.now();
  if (!next) art = null;
  render();
}

export function setupMedia(): void {
  void listen<MediaInfo | null>("media://state", ({ payload }) => apply(payload));
  void listen<string | null>("media://art", ({ payload }) => {
    art = payload;
    render();
  });
  void api
    .mediaSnapshot()
    .then((s) => {
      if (!s?.info) return;
      art = s.art;
      apply(s.info);
    })
    .catch(() => {});

  $("media-toggle").addEventListener("click", () => {
    if (!info) return;
    void (info.playing ? api.mediaPause() : api.mediaPlay()).catch(() => {});
  });
  $("media-prev").addEventListener("click", () => void api.mediaPrev().catch(() => {}));
  $("media-next").addEventListener("click", () => void api.mediaNext().catch(() => {}));

  const slider = $<HTMLInputElement>("media-seek");
  slider.addEventListener("pointerdown", () => (scrubbing = true));
  slider.addEventListener("pointerup", () => (scrubbing = false));
  slider.addEventListener("input", () => {
    const sec = Number(slider.value);
    $("media-pos").textContent = fmt(sec);
    slider.style.setProperty("--p", `${(sec / Number(slider.max || 1)) * 100}%`);
  });
  slider.addEventListener("change", () => {
    scrubbing = false;
    if (!info) return;
    info.positionSec = Number(slider.value);
    positionAt = Date.now();
    void api.mediaSeek(info.positionSec).catch(() => {});
  });

  setInterval(renderProgress, 500);
  render();
}
