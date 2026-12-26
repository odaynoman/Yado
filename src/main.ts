import { listen } from "@tauri-apps/api/event";
import "./tokens.css";
import "./styles.css";
import { api } from "./api";
import { hydrateIcons } from "./icons";
import { currentTab, isExpanded, onOpen, onTab, setupIsland } from "./island";
import { setupMedia } from "./mediaCard";
import { setupFocus } from "./focus";
import { resetMonth, setupHome } from "./home";
import { setupTray, shelfPrune } from "./tray";
import { refresh as refreshClips, setupClipboard } from "./clipboard";
import { setupSettings } from "./settings";
import { setupPopovers } from "./popovers";
import { setupTasksPage } from "./tasksPage";
import { setupAgents } from "./agents";
import { setupNotes } from "./notes";
import { refreshTasks } from "./tasksStore";
import { shelfAdd } from "./shelfStore";
import { render as renderPill, setLowBattery, showNotice } from "./pill";
import { $, fmtBytes } from "./util";

const LOW_BATTERY = 20;

let wasCharging: boolean | null = null;

async function pollSystem(): Promise<void> {
  const s = await api.systemStats().catch(() => null);
  if (!s) return;
  const meter = $("meter");
  meter.textContent = `CPU ${s.cpu}%  RAM ${s.memory}%`;
  meter.title =
    s.battery === null ? "" : `Battery ${s.battery}%${s.charging ? ", charging" : ""}`;
  setLowBattery(s.battery !== null && !s.charging && s.battery <= LOW_BATTERY ? s.battery : null);
  if (s.battery !== null && wasCharging === false && s.charging) {
    showNotice({ icon: "bolt", tone: "green", text: "Charging", detail: `${s.battery}%` }, 3000);
  }
  wasCharging = s.charging;
}

interface Alert {
  kind: "timer" | "agentDone" | "agentWaiting" | "download";
  title: string;
  detail: string;
}

/** Alerts raised by the backend. Downloads have their own handler. */
function setupAlerts(): void {
  void listen<Alert>("notch://notice", ({ payload }) => {
    if (payload.kind === "download") return;
    const waiting = payload.kind === "agentWaiting";
    showNotice(
      {
        icon: waiting ? "bell" : "check",
        tone: payload.kind === "agentDone" ? "green" : "warm",
        text: payload.title,
        detail: payload.detail,
      },
      6000,
    );
  });
}

function setupStayAwake(): void {
  const button = $("awake-btn");
  const set = (on: boolean): void => {
    button.classList.toggle("on", on);
    button.title = on ? "Staying awake. Click to stop" : "Keep this PC awake";
    button.setAttribute("aria-pressed", String(on));
    void api.setStayAwake(on).catch(() => {});
  };
  button.addEventListener("click", () => set(!button.classList.contains("on")));
  // Always starts off: a forgotten toggle would stop the PC ever sleeping.
  set(false);
}

function setupDownloads(): void {
  void listen<{ path: string; name: string; size: number }>("notch://download", ({ payload }) => {
    void shelfAdd([payload.path]);
    showNotice({
      icon: "download",
      tone: "green",
      text: payload.name,
      detail: fmtBytes(payload.size),
    });
  });
}

async function main(): Promise<void> {
  // In a plain browser (npm run dev, or the online preview) the backend is
  // faked. Release builds leave all of this out.
  const online = import.meta.env.MODE === "online";
  if (online) (await import("./online")).setup();
  if (online || (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window))) {
    await (await import("./devMock")).install();
  }

  hydrateIcons();
  setupIsland();
  setupMedia();
  setupFocus();
  setupHome();
  setupTray();
  setupClipboard();
  setupNotes();
  setupSettings();
  setupPopovers();
  setupTasksPage();
  setupDownloads();
  setupAlerts();
  setupStayAwake();
  setupAgents();

  onOpen(() => {
    resetMonth();
    // Rebuilding the lists would compete with the opening animation, and
    // what they show is already up to date in nearly every case.
    setTimeout(() => {
      void refreshTasks();
      void refreshClips();
      void shelfPrune();
      void pollSystem();
    }, 400);
  });
  onTab((tab) => {
    if (tab === "clip") void refreshClips();
  });

  void refreshTasks();
  void pollSystem();
  renderPill();
  setInterval(renderPill, 1000);
  setInterval(() => {
    if (isExpanded() && currentTab() === "clip") return;
    void pollSystem();
  }, 4000);

  if (online || (import.meta.env.DEV && !("isTauri" in window))) {
    (await import("./devMock")).demo();
    if (online) (await import("./online")).run();
  }
}

void main();
