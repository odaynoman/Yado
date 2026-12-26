//! The island shell: stage (driven by the Rust daemon), pages, tabs,
//! published size, and the "pinned open" state.

import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { $ } from "./util";

/** Visible sizes, published to the daemon for hit-testing. */
const PILL: [number, number] = [340, 44];
/** The island (324) plus the dock floating 8px below it (36). */
const SHELF: [number, number] = [580, 368];
const PAGE: [number, number] = [580, 460];

export type Tab = "home" | "agents" | "tray" | "clip" | "notes";
export type Page = "shelf" | "tasks" | "settings";

const TITLES: Record<Tab, string> = {
  home: "Home",
  agents: "Agents",
  tray: "File tray",
  clip: "Clipboard",
  notes: "Notes",
};

const island = (): HTMLElement => $("island");
const pins = new Set<string>();
const closers: (() => void)[] = [];
const tabListeners = new Set<(tab: Tab) => void>();
const openListeners = new Set<() => void>();

export function isExpanded(): boolean {
  return island().dataset.stage === "expanded";
}

export function currentTab(): Tab {
  return island().dataset.tab as Tab;
}

/** Keeps the island open while any reason holds (typing, popover, drag). */
export function pin(reason: string, on: boolean): void {
  const before = pins.size > 0;
  if (on) pins.add(reason);
  else pins.delete(reason);
  if (before !== pins.size > 0) void api.setPin(pins.size > 0);
}

/** Registers cleanup that runs whenever the island collapses. */
export function onCollapse(fn: () => void): void {
  closers.push(fn);
}

export function onTab(fn: (tab: Tab) => void): void {
  tabListeners.add(fn);
}

export function onOpen(fn: () => void): void {
  openListeners.add(fn);
}

function syncSize(): void {
  const [w, h] = !isExpanded() ? PILL : island().dataset.page === "shelf" ? SHELF : PAGE;
  void api.setIslandSize(w, h);
}

export function showTab(tab: Tab): void {
  island().dataset.tab = tab;
  $("shelf-title").textContent = TITLES[tab];
  $("agents-view").hidden = tab !== "agents";
  document.querySelectorAll<HTMLElement>(".tab").forEach((b) => {
    const on = b.dataset.tab === tab;
    b.classList.toggle("active", on);
    b.setAttribute("aria-selected", String(on));
  });
  tabListeners.forEach((fn) => fn(tab));
}

export function showPage(page: Page): void {
  island().dataset.page = page;
  pin("page", page !== "shelf");
  syncSize();
}

function blurInput(): void {
  const active = document.activeElement;
  if (active instanceof HTMLElement) active.blur();
}

/** Closes the topmost popover. Returns false if none was open. */
function closeOverlay(): boolean {
  const open = document.querySelector<HTMLElement>(".overlay:not([hidden])");
  if (!open) return false;
  open.hidden = true;
  pin("overlay", false);
  return true;
}

function reset(): void {
  blurInput();
  while (closeOverlay());
  closers.forEach((fn) => fn());
  island().dataset.page = "shelf";
  pins.clear();
  void api.setPin(false);
}

export function setupIsland(): void {
  void listen<{ stage: string }>("notch://stage", ({ payload }) => {
    const expanded = payload.stage === "expanded";
    const was = isExpanded();
    island().dataset.stage = expanded ? "expanded" : "compact";
    if (!expanded) reset();
    else if (!was) openListeners.forEach((fn) => fn());
    syncSize();
  });

  // Windows cover the pill: it waits above the edge and glides in from there.
  const tuck = (under: boolean): boolean => island().toggleAttribute("data-under", !!under);
  void listen<boolean>("notch://under", ({ payload }) => tuck(payload))
    .then(() => api.notchUnder())
    .then(tuck)
    .catch(() => {});

  // The daemon reports a click outside while something holds the pin.
  void listen("notch://outside", () => {
    if (closeOverlay()) return;
    reset();
    void api.collapseNow();
  });

  $("pill").addEventListener("click", () => void api.expandNow());

  // The keyboard shortcut opens the island and holds it, since the
  // cursor is probably nowhere near it. Pressing again closes it.
  void listen("notch://shortcut", () => {
    if (isExpanded()) {
      reset();
      void api.collapseNow();
    } else {
      void api.expandNow().then(() => pin("shortcut", true));
    }
  });
  document.querySelectorAll<HTMLButtonElement>(".tab").forEach((b) =>
    b.addEventListener("click", () => showTab(b.dataset.tab as Tab)),
  );
  $("tasks-btn").addEventListener("click", () => showPage("tasks"));
  $("settings-btn").addEventListener("click", () => showPage("settings"));
  $("settings-close").addEventListener("click", () => showPage("shelf"));
  $("t-close").addEventListener("click", () => showPage("shelf"));

  // Typing keeps the island open even if the cursor wanders off.
  const isField = (t: EventTarget | null): boolean =>
    t instanceof HTMLTextAreaElement ||
    (t instanceof HTMLInputElement && t.type !== "range");
  document.addEventListener("focusin", (e) => isField(e.target) && pin("typing", true));
  document.addEventListener("focusout", (e) => isField(e.target) && pin("typing", false));

  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape" || e.defaultPrevented) return;
    if (closeOverlay()) return;
    if (island().dataset.page !== "shelf") {
      showPage("shelf");
      return;
    }
    reset();
    void api.collapseNow();
  });

  showTab("home");
  syncSize();
}
