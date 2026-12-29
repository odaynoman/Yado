//! Fake backend so the UI can be developed in a normal browser.
//! Only imported in dev builds when Tauri is absent.

import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { dateKey } from "./util";

let installed = false;

/** What the interface tells its backend; the online preview acts on it. */
export const host = { stage: "compact", pin: false, width: 340, height: 44 };

/** Sizes of files dropped on the online preview. */
export const droppedSizes = new Map<string, number>();

function setStage(stage: "compact" | "expanded"): void {
  host.stage = stage;
  void emit("notch://stage", { stage });
}

function cover(): string {
  const c = document.createElement("canvas");
  c.width = c.height = 96;
  const g = c.getContext("2d")!;
  const fill = g.createLinearGradient(0, 0, 96, 96);
  fill.addColorStop(0, "#e8643c");
  fill.addColorStop(1, "#5b2a86");
  g.fillStyle = fill;
  g.fillRect(0, 0, 96, 96);
  return c.toDataURL();
}

function agentSessions() {
  const ms = Date.now();
  // Add ?busy to the address to preview nobody waiting.
  const claude = location.search.includes("busy")
    ? { status: "running", since: ms - 192_000 }
    : { status: "waiting", since: ms - 41_000 };
  return [
    { id: "a", tool: "claude", title: "Fix the checkout flow", project: "shop", ...claude },
    { id: "b", tool: "codex", title: "api", project: "api", status: "running", since: ms - 192_000 },
    { id: "c", tool: "opencode", title: "Write migration for orders table", project: "api", status: "idle", since: ms - 1_500_000 },
    { id: "d", tool: "cursor", title: "landing", project: "landing", status: "idle", since: ms - 7_300_000 },
  ];
}

export async function install(): Promise<void> {
  installed = true;
  const now = Math.floor(Date.now() / 1000);
  const day = (offset: number): string => dateKey(new Date(Date.now() + offset * 86_400_000));
  let tasks: Record<string, any>[] = [
    { id: 1, title: "Review the release build", due_date: dateKey(), duration_min: 25 },
    { id: 2, title: "Reply to Sam about the logo", due_date: dateKey(), duration_min: null },
    { id: 3, title: "Plan next sprint", due_date: null, duration_min: 45 },
    { id: 4, title: "Sent the invoice", due_date: day(0), duration_min: null, done_ts: now - 60 },
    { id: 5, title: "Fixed the build", due_date: day(-1), duration_min: null, done_ts: now - 86_400 },
    { id: 6, title: "Booked flights early", due_date: day(1), duration_min: null, done_ts: now - 30 },
    { id: 7, title: "Call the bank", due_date: day(1), duration_min: null },
  ].map((t) => ({
    notes: null,
    created_ts: now,
    ...t,
    done_ts: "done_ts" in t ? (t.done_ts as number) : null,
    done: "done_ts" in t,
  }));
  let clips = [
    { id: 1, kind: "link", content: "https://github.com/tauri-apps/tauri/releases", pinned: false },
    { id: 2, kind: "color", content: "#ff9f0a", pinned: false },
    { id: 3, kind: "text", content: "Meeting moved to Thursday at 14:00, same room.", pinned: true },
    { id: 4, kind: "files", content: "C:\\Users\\me\\Desktop\\invoice.pdf", pinned: false },
    { id: 5, kind: "text", content: "npm run tauri build", pinned: false },
    { id: 6, kind: "color", content: "#3b7bff", pinned: false },
  ].map((c, i) => ({ ...c, ts: now - i * 400 }));

  const tracks = [
    { title: "Midnight City", artist: "M83", durationSec: 244 },
    { title: "Intro", artist: "The xx", durationSec: 128 },
    { title: "Nightcall", artist: "Kavinsky", durationSec: 258 },
  ];
  const player = { track: 0, playing: true, at: 71, since: Date.now() };
  const position = (): number =>
    player.at + (player.playing ? (Date.now() - player.since) / 1000 : 0);
  const mediaInfo = () => ({
    ...tracks[player.track],
    app: "Spotify",
    playing: player.playing,
    positionSec: Math.floor(position()),
  });
  const play = (change: Partial<typeof player>): null => {
    Object.assign(player, { at: position() }, change, { since: Date.now() });
    void emit("media://state", mediaInfo());
    return null;
  };
  let timer: ReturnType<typeof setTimeout> | undefined;
  let alertsCleared = false;
  let linked = location.search.includes("live");
  let prefs: Record<string, unknown> = {
    soundTimer: true,
    soundAgent: true,
    soundDownload: true,
    peek: true,
    agentAlerts: true,
    cursorAlerts: false,
    agentMinSecs: 20,
  };

  mockWindows("main");
  mockIPC(
    (cmd, payload) => {
      const args = (payload ?? {}) as Record<string, any>;
      switch (cmd) {
        case "list_tasks":
          return tasks.map((t) => ({ ...t }));
        case "set_task_done": {
          const t = tasks.find((x) => x.id === args.id);
          if (t) {
            t.done = args.done;
            t.done_ts = args.done ? Math.floor(Date.now() / 1000) : null;
          }
          return null;
        }
        case "add_task": {
          const task = {
            id: Math.max(0, ...tasks.map((t) => t.id)) + 1,
            title: args.title,
            notes: args.notes ?? null,
            due_date: args.dueDate ?? null,
            duration_min: args.durationMin ?? null,
            created_ts: Math.floor(Date.now() / 1000),
            done: false,
            done_ts: null,
          };
          tasks = [...tasks, task];
          return { ...task };
        }
        case "update_task":
          tasks = tasks.map((t) =>
            t.id === args.id
              ? { ...t, title: args.title, notes: args.notes, due_date: args.dueDate, duration_min: args.durationMin }
              : t,
          );
          return null;
        case "set_task_duration":
          tasks = tasks.map((t) => (t.id === args.id ? { ...t, duration_min: args.duration_min ?? args.durationMin } : t));
          return null;
        case "delete_task":
          tasks = tasks.filter((t) => t.id !== args.id);
          return null;
        case "clip_copy": {
          const clip = clips.find((c) => c.id === args.id);
          if (clip) void navigator.clipboard?.writeText(clip.content).catch(() => {});
          return null;
        }
        case "clip_clear":
          clips = clips.filter((c) => c.pinned);
          return null;
        case "clip_list":
          return [...clips].sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.ts - a.ts);
        case "clip_delete":
          clips = clips.filter((c) => c.id !== args.id);
          return null;
        case "clip_pin":
          clips = clips.map((c) => (c.id === args.id ? { ...c, pinned: args.pinned } : c));
          return null;
        case "file_info":
          return (args.paths as string[]).map((path, i) => ({
            path,
            exists: true,
            isDir: !path.includes("."),
            size: droppedSizes.get(path) ?? 48_000 * (i + 1) ** 3,
          }));
        case "file_thumb":
          return null;
        case "system_stats":
          return { cpu: 14, memory: 58, battery: 82, charging: false };
        case "media_snapshot":
          return {
            info: mediaInfo(),
            art: cover(),
          };
        case "media_play":
          return play({ playing: true });
        case "media_pause":
          return play({ playing: false });
        case "media_next":
          return play({ track: (player.track + 1) % tracks.length, at: 0 });
        case "media_prev":
          return play({ track: (player.track + tracks.length - 1) % tracks.length, at: 0 });
        case "media_seek":
          return play({ at: args.positionSec });
        case "timer_arm":
          clearTimeout(timer);
          if (args.seconds) {
            timer = setTimeout(() => {
              const focus = args.kind === "focus";
              void emit("timer://done", args.kind);
              void emit("notch://notice", {
                kind: "timer",
                title: focus ? "Focus complete" : "Break over",
                detail: focus ? args.title || "Time for a break" : "Back to it",
              });
            }, args.seconds * 1000);
          }
          return null;
        case "set_pin":
          host.pin = args.pin;
          return null;
        case "set_island_size":
          host.width = args.width;
          host.height = args.height;
          return null;
        case "get_stats":
          return {
            today: 42,
            total: 1830,
            streak: 12,
            top_apps: [],
            heatmap: Array.from({ length: 54 }, (_, i) => {
              const d = new Date();
              d.setDate(d.getDate() - i);
              return { date: dateKey(d), count: (i * 7) % 23 };
            }),
          };
        case "recent_apps":
          return [
            { app: "code.exe", count: 210 },
            { app: "chrome.exe", count: 160 },
            { app: "spotify.exe", count: 40 },
          ];
        case "get_config":
          return { mode: "all", apps: [], watch_folders: null };
        case "autostart_enabled":
          return true;
        case "get_app_icon":
          return null;
        case "alert_history_clear":
          alertsCleared = true;
          return null;
        case "alert_history":
          return alertsCleared ? [] : [
            { kind: "agentDone", title: "Claude finished", detail: "Fix the checkout flow · 4m 12s", ts: now - 180 },
            { kind: "agentWaiting", title: "Claude needs you", detail: "Write migration", ts: now - 900 },
            { kind: "download", title: "report.pdf", detail: "Downloaded", ts: now - 4000 },
            { kind: "timer", title: "Focus complete", detail: "Time for a break", ts: now - 9000 },
          ];
        case "get_prefs":
          return prefs;
        case "set_prefs":
          prefs = args.prefs;
          return null;
        case "claude_limits":
          // Add ?live to the address to preview real limits.
          return location.search.includes("live")
            ? {
                status: "ok",
                windows: [
                  { label: "Session", usedPercent: 73, resetsAt: new Date(Date.now() + 5_400_000).toISOString() },
                  { label: "Week", usedPercent: 7, resetsAt: new Date(Date.now() + 397_000_000).toISOString() },
                  { label: "Week (Opus)", usedPercent: 92, resetsAt: new Date(Date.now() + 397_000_000).toISOString() },
                ],
                asOf: Date.now() - 120_000,
                source: "code",
              }
            : { status: "unavailable", windows: [], asOf: 0 };
        case "claude_link_state":
          return { available: true, connected: linked };
        case "claude_link_set":
          linked = args.on;
          return null;
        case "agent_requests":
          // Add ?ask to the address to preview permission requests, ?ask=1 for one.
          return location.search.includes("ask")
            ? [
                { id: "1", sessionId: "a", project: "shop", tool: "Bash", detail: "npm run test -- checkout\ngit push origin fix/checkout\n\ndescription: Run the checkout tests, then push", complete: true, since: Date.now() },
                { id: "2", sessionId: "a", project: "shop", tool: "Edit", detail: "src/cart.ts\n\nReplace:\nconst tax = 0;\n\nWith:\nconst tax = subtotal * rate;", complete: true, since: Date.now() },
              ].slice(0, Number(new URLSearchParams(location.search).get("ask")) || 2)
            : [];
        case "answer_request":
          // The session carries on, as it would after a real answer.
          setTimeout(() => {
            history.replaceState(null, "", "?live&busy");
            void emit("agents://live", agentSessions());
          }, 300);
          return null;
        case "open_path":
          // Only the links lead anywhere; the sample files do not exist.
          if (String(args.path).startsWith("https://")) window.open(args.path, "_blank", "noopener");
          return null;
        case "focus_agent":
          return true;
        case "agents_live":
          return agentSessions();
        case "agents_usage": {
          const hour = now - (now % 3600);
          const series = (scale: number, cost: number) =>
            Array.from({ length: 7 }, (_, i) => ({
              hour: hour - i * 86_400,
              input: scale * (((i * 5) % 7) + 1) * 900,
              output: scale * (((i * 3) % 7) + 1) * 700,
              cacheRead: scale * (((i * 5) % 7) + 1) * 21_000,
              cacheWrite: scale * 4_000,
              cost,
            }));
          return {
            tools: [
              { tool: "claude", hours: series(40, 0) },
              { tool: "codex", hours: series(9, 0) },
              { tool: "opencode", hours: series(18, 0.42) },
            ],
            cursor: { lastUsed: Date.now() - 10 * 86_400_000, week: 0, month: 1240 },
            antigravityLastUsed: Date.now() - 137 * 86_400_000,
            installed: ["claude", "codex", "opencode", "cursor", "antigravity"],
            codexLimits: [
              { windowMinutes: 300, usedPercent: 38, resetsAt: now + 6600 },
              { windowMinutes: 10080, usedPercent: 71, resetsAt: now + 300_000 },
            ],
          };
        }
        case "expand_now":
          setStage("expanded");
          return null;
        case "collapse_now":
          setStage("compact");
          return null;
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  if (!localStorage.getItem("yado.notes.v2")) {
    const note = (id: string, text: string, pinned: boolean, ago: number) => ({
      id, text, pinned, updated: Date.now() - ago,
    });
    localStorage.setItem(
      "yado.notes.v2",
      JSON.stringify([
        note("n1", "# Weekend trip\n- [x] Book the train\n- [x] Find the charger\n- [ ] Print the tickets\n- [ ] Ask Sam about dinner\nHotel check-in is after 15:00", true, 240_000),
        note("n2", "# Reading list\n- Thinking in Systems\n- The Design of Everyday Things", false, 7_200_000),
        note("n3", "Call the landlord about the window", false, 90_000_000),
      ]),
    );
  }
  if (!localStorage.getItem("yado.tray")) {
    localStorage.setItem(
      "yado.tray",
      JSON.stringify([
        "C:\\Users\\me\\Desktop\\Keynote deck.pdf",
        "C:\\Users\\me\\Pictures\\lake.jpg",
        "C:\\Users\\me\\Documents\\Archive",
        "C:\\Users\\me\\Desktop\\notes.md",
      ]),
    );
  }
}

/** Opens the island so there is something to look at. For screenshots:
 *  `?closed` keeps the pill, `?tab=agents&view=sessions` picks a tab. */
export function demo(): void {
  if (!installed) return;
  const params = new URLSearchParams(location.search);
  const tab = params.get("tab");
  if (tab) document.querySelector<HTMLElement>(`.tab[data-tab="${tab}"]`)?.click();
  if (params.get("page") === "tasks") document.getElementById("tasks-btn")?.click();
  const view = params.get("view");
  if (view) document.querySelector<HTMLElement>(`#agents-view [data-view="${view}"]`)?.click();
  if (!params.has("closed")) setStage("expanded");
}
