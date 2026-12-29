//! Settings page: startup, activity history and app tracking.

import { getVersion } from "@tauri-apps/api/app";
import { api } from "./api";
import { applyAppIcon } from "./appIcon";
import { icon } from "./icons";
import { getLimits, setLimits } from "./limits";
import type { AppCount, Prefs, Stats, WidgetConfig } from "./types";
import { $, dateKey, el } from "./util";

/** 18 columns x 3 rows of days ending today. */
const HEATMAP_DAYS = 54;

let cfg: WidgetConfig = { mode: "all", apps: [], watch_folders: null };
let recent: AppCount[] = [];
let prefs: Prefs | null = null;

type Toggle = Exclude<keyof Prefs, "agentMinSecs">;

const prefSwitches = (): NodeListOf<HTMLButtonElement> =>
  document.querySelectorAll<HTMLButtonElement>("[data-pref]");

function renderPrefs(): void {
  prefSwitches().forEach((sw) => {
    const on = !!prefs?.[sw.dataset.pref as Toggle];
    sw.classList.toggle("on", on);
    sw.setAttribute("aria-checked", String(on));
  });
}

const displayName = (app: string): string => app.replace(/\.exe$/i, "");

function appIcon(app: string): HTMLElement {
  const node = el("span", "usage-ico");
  applyAppIcon(node, app, icon("file", 13));
  return node;
}

function renderActivity(stats: Stats): void {
  $("activity-summary").textContent =
    `${stats.streak} day streak · ${stats.today} today · ${stats.total} total`;

  const counts = new Map(stats.heatmap.map((d) => [d.date, d.count]));
  const max = Math.max(4, ...stats.heatmap.map((d) => d.count));
  const cells: HTMLElement[] = [];
  for (let i = HEATMAP_DAYS - 1; i >= 0; i--) {
    const d = new Date();
    d.setDate(d.getDate() - i);
    const count = counts.get(dateKey(d)) ?? 0;
    const cell = el("div", "cell");
    cell.dataset.level = String(count ? Math.min(4, Math.ceil((count * 4) / max)) : 0);
    cell.title = `${d.toLocaleDateString(undefined, { month: "short", day: "numeric" })}: ${count}`;
    cells.push(cell);
  }
  $("heatmap").replaceChildren(...cells);
}

function renderUsage(): void {
  const max = Math.max(1, ...recent.map((r) => r.count));
  const total = recent.reduce((sum, r) => sum + r.count, 0) || 1;
  $("usage-list").replaceChildren(
    ...recent.slice(0, 5).map((r) => {
      const row = el("div", "usage-row");
      const bar = el("div", "usage-bar");
      const fill = el("div", "usage-bar-fill");
      fill.style.width = `${Math.max(4, (r.count / max) * 100)}%`;
      bar.appendChild(fill);
      row.append(
        appIcon(r.app),
        el("span", "usage-name", displayName(r.app)),
        bar,
        el("span", "usage-share", `${Math.round((r.count / total) * 100)}%`),
      );
      return row;
    }),
  );
}

function renderTracking(): void {
  document.querySelectorAll<HTMLElement>("#mode-seg .seg-btn").forEach((b) => {
    b.classList.toggle("active", b.dataset.mode === cfg.mode);
  });

  const names = new Set<string>([
    ...cfg.apps.map((a) => a.toLowerCase()),
    ...recent.map((a) => a.app.toLowerCase()),
  ]);
  const chosen = (n: string): boolean => cfg.apps.some((a) => a.toLowerCase() === n);

  const rows = [...names].sort().map((n) => {
    const row = el("div", "row");
    const sw = el("button", "switch");
    sw.setAttribute("role", "switch");
    sw.classList.toggle("on", cfg.mode === "all" || chosen(n));
    sw.addEventListener("click", () => {
      if (cfg.mode === "all") {
        cfg.mode = "allowlist";
        cfg.apps = [...names];
      }
      cfg.apps = chosen(n)
        ? cfg.apps.filter((a) => a.toLowerCase() !== n)
        : [...cfg.apps, n];
      renderTracking();
    });
    row.append(appIcon(n), el("span", "row-name", displayName(n)), sw);
    return row;
  });
  $("app-list").replaceChildren(
    ...(rows.length ? rows : [el("span", "empty", "No apps seen yet")]),
  );
}

function loadLimits(): void {
  const l = getLimits();
  $<HTMLSelectElement>("week-day").value = String(l.weekDay);
  $<HTMLInputElement>("week-time").value = `${String(l.weekHour).padStart(2, "0")}:00`;
  $<HTMLInputElement>("cap-5h").value = l.cap5h ? String(l.cap5h) : "";
  $<HTMLInputElement>("cap-week").value = l.capWeek ? String(l.capWeek) : "";
}

function saveLimits(): void {
  const number = (id: string): number | null => Number($<HTMLInputElement>(id).value) || null;
  setLimits({
    weekDay: Number($<HTMLSelectElement>("week-day").value),
    weekHour: Number($<HTMLInputElement>("week-time").value.split(":")[0]) || 0,
    cap5h: number("cap-5h"),
    capWeek: number("cap-week"),
  });
}

async function loadLink(): Promise<void> {
  const state = await api.claudeLinkState().catch(() => null);
  $("link-group").hidden = !state?.available;
  $("link-switch").classList.toggle("on", !!state?.connected);
  $("link-switch").setAttribute("aria-checked", String(!!state?.connected));
}

export async function loadSettings(): Promise<void> {
  loadLimits();
  void loadLink();
  void api
    .getPrefs()
    .then((p) => {
      prefs = p;
      renderPrefs();
    })
    .catch(() => {});
  try {
    const [loaded, apps, stats, autostart] = await Promise.all([
      api.getConfig(),
      api.recentApps(),
      api.getStats(),
      api.autostartEnabled().catch(() => false),
    ]);
    cfg = {
      mode: loaded.mode === "allowlist" ? "allowlist" : "all",
      apps: loaded.apps ?? [],
      watch_folders: loaded.watch_folders ?? null,
    };
    recent = apps;
    $("autostart-switch").classList.toggle("on", autostart);
    $<HTMLInputElement>("folders-input").value = (cfg.watch_folders ?? []).join("; ");
    renderActivity(stats);
    renderUsage();
    renderTracking();
  } catch (err) {
    console.error("[settings] load failed:", err);
  }
}

async function save(): Promise<void> {
  const raw = $<HTMLInputElement>("folders-input").value;
  const folders = raw.split(/[;\n]/).map((s) => s.trim()).filter(Boolean);
  const hint = $("save-hint");
  try {
    await api.saveConfig({
      mode: cfg.mode,
      apps: cfg.apps.map((a) => (a.includes(".") ? a : `${a}.exe`)),
      watch_folders: folders.length ? folders : null,
    });
    hint.textContent = "Saved";
  } catch {
    hint.textContent = "Could not save";
  }
  hint.hidden = false;
  setTimeout(() => (hint.hidden = true), 2500);
}

export function setupSettings(): void {
  $("settings-btn").addEventListener("click", () => void loadSettings());
  $("save-btn").addEventListener("click", () => void save());

  // Alert switches take effect immediately.
  prefSwitches().forEach((sw) =>
    sw.addEventListener("click", () => {
      if (!prefs) return;
      const key = sw.dataset.pref as Toggle;
      prefs = { ...prefs, [key]: !prefs[key] };
      renderPrefs();
      void api.setPrefs(prefs).catch((err) => console.error("[settings] prefs:", err));
    }),
  );
  $("test-sound").addEventListener("click", () => void api.testSound());
  for (const id of ["week-day", "week-time", "cap-5h", "cap-week"]) {
    $(id).addEventListener("change", saveLimits);
  }

  document.querySelectorAll<HTMLButtonElement>("#mode-seg .seg-btn").forEach((b) =>
    b.addEventListener("click", () => {
      cfg.mode = b.dataset.mode as WidgetConfig["mode"];
      if (cfg.mode === "all") cfg.apps = [];
      renderTracking();
    }),
  );

  const input = $<HTMLInputElement>("app-input");
  const add = (): void => {
    const name = input.value.trim().toLowerCase();
    if (!name) return;
    if (!cfg.apps.some((a) => a.toLowerCase() === name)) {
      cfg.apps = [...cfg.apps, name];
      cfg.mode = "allowlist";
    }
    input.value = "";
    renderTracking();
  };
  $("app-add").addEventListener("click", add);
  input.addEventListener("keydown", (e) => e.key === "Enter" && add());

  const repo = "https://github.com/odaynoman/Yado";
  void getVersion()
    .then((v) => v && ($("about-version").textContent = `Yado Notch ${v}`))
    .catch(() => {});
  $("about-star").addEventListener("click", () => void api.openPath(repo).catch(() => {}));
  $("about-issue").addEventListener("click", () => {
    void api.openPath(`${repo}/issues/new/choose`).catch(() => {});
  });

  const linkHint = $("link-hint").textContent;
  $("link-switch").addEventListener("click", () => {
    const on = !$("link-switch").classList.contains("on");
    void api
      .claudeLinkSet(on)
      .then(() => ($("link-hint").textContent = linkHint))
      .catch((err) => ($("link-hint").textContent = `Nothing was changed. ${err}`))
      .then(loadLink);
  });

  $("autostart-switch").addEventListener("click", () => {
    const sw = $("autostart-switch");
    const enable = !sw.classList.contains("on");
    sw.classList.toggle("on", enable);
    void api.autostartSet(enable).catch(() => sw.classList.toggle("on", !enable));
  });
}
