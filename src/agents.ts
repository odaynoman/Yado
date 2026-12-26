//! Agents tab: usage rings per tool, live sessions and recent alerts.

import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import antigravityLogo from "./assets/logos/antigravity.png";
import claudeLogo from "./assets/logos/claude.svg";
import codexLogo from "./assets/logos/codex.svg";
import cursorLogo from "./assets/logos/cursor.png";
import opencodeLogo from "./assets/logos/opencode.png";
import { currentTab, isExpanded, onOpen, onTab, showTab } from "./island";
import { getLimits, sessionWindows, weekWindow } from "./limits";
import { setAgentsActivity } from "./pill";
import type { AgentRequest, AgentSession, AgentTool, AgentUsage, ClaudeLimits, HourUsage } from "./types";
import { $, el, fmtAgo } from "./util";

type View = "usage" | "sessions" | "recent";

export const TOOL_NAMES: Record<AgentTool, string> = {
  claude: "Claude",
  codex: "Codex",
  opencode: "OpenCode",
  cursor: "Cursor",
  antigravity: "Antigravity",
};

const LOGOS: Record<AgentTool, string> = {
  claude: claudeLogo,
  codex: codexLogo,
  opencode: opencodeLogo,
  cursor: cursorLogo,
  antigravity: antigravityLogo,
};

const ORDER: AgentTool[] = ["claude", "codex", "opencode", "cursor", "antigravity"];
const USAGE_EVERY_MS = 60_000;

let sessions: AgentSession[] = [];
let usage: AgentUsage | null = null;
let usageAt = 0;
let loading = false;
let view: View = "usage";
let claude: ClaudeLimits | null = null;
let claudeAt = 0;
/** The tool whose detail card is showing. */
let selected: AgentTool | null = null;
/** Permissions waiting for an answer, oldest first. */
let requests: AgentRequest[] = [];

const visible = (): boolean => isExpanded() && currentTab() === "agents";

/** 45s, 12m, 3h 5m, 2d 4h */
function fmtSpan(ms: number): string {
  const sec = Math.max(0, Math.floor(ms / 1000));
  if (sec < 60) return `${sec}s`;
  if (sec < 3600) return `${Math.floor(sec / 60)}m`;
  if (sec < 86_400) return `${Math.floor(sec / 3600)}h ${Math.floor((sec % 3600) / 60)}m`;
  return `${Math.floor(sec / 86_400)}d ${Math.floor((sec % 86_400) / 3600)}h`;
}

const until = (unixSec: number): string => fmtSpan(unixSec * 1000 - Date.now());

function logo(tool: AgentTool, className: string): HTMLElement {
  const node = el("span", className);
  const img = el("img");
  img.src = LOGOS[tool];
  img.alt = TOOL_NAMES[tool];
  node.append(img);
  return node;
}

// ---------- usage ----------

/** One limit window: a line under the dials, and the ring for the first. */
interface Meter {
  label: string;
  /** Share used, 0..1. */
  used: number;
  /** When it resets, e.g. "in 3h 5m". */
  reset: string;
  /** False when measured against your own busiest: nothing runs out. */
  limit: boolean;
}

interface Reading {
  /** The number under the dial. */
  value: string;
  /** Shortest window first; the ring shows it. */
  meters: Meter[];
  /** Plain counts for tools that report no limit. */
  facts?: [string, string][];
  /** Where the numbers come from, in a few words. */
  note: string;
  /** Old enough that its age matters more than what the tool is doing. */
  stale?: boolean;
}

const SVG = "http://www.w3.org/2000/svg";

/** Against a real limit: green while there is room, then warmer as it
 *  fills. A window compared with past use stays one calm colour. */
function level({ used, limit }: Meter): string {
  if (!limit) return "#6ea8ff";
  if (used >= 0.9) return "#ff453a";
  if (used >= 0.75) return "#ff9f0a";
  if (used >= 0.5) return "#ffd60a";
  return "#30d158";
}

const percent = (f: number): string => `${Math.round(Math.min(f, 9.99) * 100)}%`;

function hoursOf(tool: AgentTool): HourUsage[] {
  return usage?.tools.find((t) => t.tool === tool)?.hours ?? [];
}

function estimate(tool: AgentTool): Reading {
  const hours = hoursOf(tool);
  const limits = getLimits();
  // The caps and reset day are the ones typed in for Claude.
  const mine = tool === "claude";
  const five = sessionWindows(hours);
  const week = weekWindow(
    hours,
    mine && limits.weekDay >= 0 ? { day: limits.weekDay, hour: limits.weekHour } : null,
  );
  const cap5 = (mine && limits.cap5h && limits.cap5h * 1e6) || five.busiest;
  const capW = (mine && limits.capWeek && limits.capWeek * 1e6) || week.busiest;
  const f5 = cap5 ? five.used / cap5 : 0;

  return {
    value: `~${percent(f5)}`,
    meters: [
      {
        label: "5 hours",
        used: f5,
        reset: five.resetsAt ? `in ~${until(five.resetsAt)}` : "",
        limit: mine && !!limits.cap5h,
      },
      {
        label: week.resetsAt ? "Week" : "7 days",
        used: capW ? week.used / capW : 0,
        reset: week.resetsAt ? `in ${until(week.resetsAt)}` : "",
        limit: mine && !!limits.capWeek,
      },
    ],
    note: "Estimate from activity on this PC",
  };
}

function claudeLive(): Reading | null {
  if (claude?.status !== "ok") return null;
  const meters = claude.windows.slice(0, 3).map((w) => {
    const at = w.resetsAt ? Date.parse(w.resetsAt) : 0;
    const over = at > 0 && at <= Date.now();
    return {
      label: w.label,
      // Past its reset the old figure no longer counts.
      used: over ? 0 : w.usedPercent / 100,
      reset: at && !over ? `in ${fmtSpan(at - Date.now())}` : "",
      limit: true,
    };
  });
  const age = Date.now() - claude.asOf;
  const when = age < 60_000 ? "just now" : `${fmtSpan(age)} ago`;
  return {
    value: percent(meters[0].used),
    meters,
    note: `From ${claude.source === "code" ? "Claude Code" : "the Claude app"}, ${when}`,
    stale: age > 15 * 60_000,
  };
}

/** Codex reports real limits when signed in with a ChatGPT plan. */
function codexLive(): Reading | null {
  const live = (usage?.codexLimits ?? [])
    .filter((l) => !l.resetsAt || l.resetsAt * 1000 > Date.now())
    .sort((a, b) => a.windowMinutes - b.windowMinutes);
  if (!live.length) return null;
  const meters = live.slice(0, 3).map((l) => ({
    label:
      l.windowMinutes < 1440
        ? `${Math.round(l.windowMinutes / 60)} hours`
        : l.windowMinutes <= 10_080
          ? "Week"
          : "Month",
    used: l.usedPercent / 100,
    reset: l.resetsAt ? `in ${until(l.resetsAt)}` : "",
    limit: true,
  }));
  return { value: percent(meters[0].used), meters, note: "Live from Codex" };
}

const activity = (value: string, note: string): Reading => ({ value, meters: [], note });

function reading(tool: AgentTool): Reading {
  if (tool === "claude") {
    const live = claudeLive();
    if (live) return live;
    // No percentage without a real figure, unless you set your own caps.
    const caps = getLimits();
    if (caps.cap5h || caps.capWeek) return estimate(tool);
    return activity(ago(lastUsed(tool)), "Connect Claude Code in Settings to see your limits");
  }
  if (tool === "codex") {
    const live = codexLive();
    if (live) return live;
  }
  if (tool === "cursor") {
    return {
      ...activity(ago(lastUsed(tool)), "Cursor keeps its plan limits online"),
      facts: [
        ["AI edits this week", (usage?.cursor.week ?? 0).toLocaleString()],
        ["AI edits in 30 days", (usage?.cursor.month ?? 0).toLocaleString()],
      ],
    };
  }
  if (tool === "antigravity") {
    return activity(ago(lastUsed(tool)), "Antigravity does not record usage on this PC");
  }
  if (!hoursOf(tool).length) return activity("–", "No usage recorded yet");
  return activity(ago(lastUsed(tool)), `${TOOL_NAMES[tool]} has not reported any limits`);
}

/** The latest real activity, unix ms; 0 if none is on record. */
function lastUsed(tool: AgentTool): number {
  if (tool === "cursor") return usage?.cursor.lastUsed ?? 0;
  if (tool === "antigravity") return usage?.antigravityLastUsed ?? 0;
  const hours = hoursOf(tool);
  return hours.length ? hours[hours.length - 1].hour * 1000 : 0;
}

function ago(ms: number): string {
  if (!ms) return "–";
  const days = Math.floor((Date.now() - ms) / 86_400_000);
  return days < 1 ? "today" : `${days}d ago`;
}

/** Tools you actually use: a session right now, or activity this month. */
function shownTools(): AgentTool[] {
  const since = Date.now() - 30 * 86_400_000;
  return ORDER.filter(
    (tool) => sessions.some((s) => s.tool === tool) || lastUsed(tool) > since,
  );
}

const stateOf = (tool: AgentTool): "waiting" | "busy" | "" => {
  const mine = sessions.filter((s) => s.tool === tool);
  if (mine.some((s) => s.status === "waiting")) return "waiting";
  return mine.some((s) => s.status === "running") ? "busy" : "";
};

function arc(svg: SVGElement, r: number, width: number, meter?: Meter): void {
  const length = 2 * Math.PI * r;
  const circle = (stroke: string, shown: number | null): void => {
    const c = document.createElementNS(SVG, "circle");
    c.setAttribute("cx", "32");
    c.setAttribute("cy", "32");
    c.setAttribute("r", String(r));
    c.setAttribute("fill", "none");
    c.setAttribute("stroke", stroke);
    c.setAttribute("stroke-width", String(width));
    if (shown !== null) {
      c.setAttribute("stroke-linecap", "round");
      c.setAttribute("stroke-dasharray", `${shown * length} ${length}`);
      c.setAttribute("transform", "rotate(-90 32 32)");
    }
    svg.appendChild(c);
  };
  circle("rgba(255,255,255,0.12)", null);
  if (meter?.used) circle(level(meter), Math.max(0.02, Math.min(1, meter.used)));
}

function dial(tool: AgentTool): HTMLElement {
  const r = reading(tool);
  const state = stateOf(tool);
  const node = el("button", `dial ${state}`);
  node.dataset.tool = tool;
  node.setAttribute(
    "aria-label",
    `${TOOL_NAMES[tool]} ${r.value}${state === "busy" ? ", working" : state ? ", needs you" : ""}`,
  );

  const face = el("span", "dial-face");
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 64 64");
  arc(svg, 29, 4, r.meters[0]);
  face.append(svg, logo(tool, "dial-logo"));
  if (state === "busy") face.append(el("i", "dial-spin"));

  node.append(face, el("strong", "dial-value", r.value), el("span", "dial-name", TOOL_NAMES[tool]));
  node.addEventListener("pointerenter", () => select(tool));
  node.addEventListener("click", () => select(tool));
  return node;
}

function renderDetail(): void {
  const box = $("usage-detail");
  box.hidden = !selected;
  if (!selected) return;
  const tool = selected;
  const r = reading(tool);

  const rows = r.meters.map((m) => {
    const row = el("div", "meter-row");
    const bar = el("div", "usage-bar");
    const fill = el("i");
    fill.style.width = `${Math.min(100, m.used * 100)}%`;
    fill.style.background = level(m);
    bar.append(fill);
    const reset = el("span", "meter-reset", m.reset);
    reset.title = m.reset ? `Resets ${m.reset}` : "";
    row.append(el("span", "meter-label", m.label), bar, el("strong", "", `${r.value.startsWith("~") ? "~" : ""}${percent(m.used)}`), reset);
    return row;
  });

  for (const [label, value] of r.facts ?? []) {
    const row = el("div", "fact-row");
    row.append(el("span", "", label), el("strong", "", value));
    rows.push(row);
  }

  // What this tool is doing right now matters more than where numbers come from.
  const now = r.stale ? undefined : sessions.find((s) => s.tool === tool && s.status !== "idle");
  const note = el(
    "button",
    now ? `detail-note ${now.status}` : "detail-note",
    now ? `${now.status === "waiting" ? "Needs you" : "Working"}: ${now.title || now.project} ›` : r.note,
  );
  note.title = r.note;
  if (now) note.addEventListener("click", () => void jump(now));
  box.replaceChildren(...rows, note);
}

function select(tool: AgentTool): void {
  selected = tool;
  document.querySelectorAll<HTMLElement>(".dial").forEach((n) => {
    n.classList.toggle("selected", n.dataset.tool === tool);
  });
  renderDetail();
}

function renderCards(): void {
  const box = $("dials");
  const tools = usage ? shownTools() : [];
  if (!tools.length) {
    selected = null;
    box.replaceChildren(
      el("span", "empty", usage ? "No coding agent used in the last 30 days." : "Reading usage…"),
    );
    renderDetail();
    return;
  }
  const dials = tools.map(dial);
  box.replaceChildren(...dials);
  if (!selected || !tools.includes(selected)) {
    // Start on whatever needs attention.
    selected =
      tools.find((t) => stateOf(t) === "waiting") ??
      tools.find((t) => stateOf(t) === "busy") ??
      tools[0];
  }
  select(selected);
}

async function loadClaude(): Promise<void> {
  if (Date.now() - claudeAt < 30_000) return;
  claudeAt = Date.now();
  const next = await api.claudeLimits().catch(() => null);
  if (next?.status === "ok" || !claude) claude = next;
  if (view === "usage") renderCards();
}

// ---------- sessions & alerts ----------

function sessionRow(s: AgentSession): HTMLElement {
  const row = el("div", `agent-row ${s.status}`);
  const body = el("div", "agent-body");
  const name = TOOL_NAMES[s.tool];
  const sub = s.project && s.project !== s.title ? `${name} · ${s.project}` : name;
  body.append(el("span", "agent-title", s.title || s.project), el("span", "agent-sub", sub));

  const state = el("span", "agent-state");
  const age = Date.now() - s.since;
  if (s.status === "running") {
    state.append(el("i", "spinner"), el("span", "", fmtSpan(age)));
    state.title = "Working";
  } else if (s.status === "waiting") {
    state.textContent = "Needs you";
  } else {
    state.textContent = s.since ? `idle ${fmtSpan(age)}` : "idle";
  }
  row.append(logo(s.tool, "agent-ico"), body, state);
  row.classList.add("jumpable");
  row.title = "Go to this session";
  row.addEventListener("click", () => void jump(s));
  return row;
}

/** Brings the terminal or editor running a session to the front. */
async function jump(s: AgentSession): Promise<void> {
  if (await api.focusAgent(s.tool, s.pid).catch(() => false)) void api.collapseNow();
}

function renderSessions(): void {
  const list = $("agents-list");
  const scroll = list.scrollTop;
  list.replaceChildren(
    ...(sessions.length
      ? sessions.slice(0, 20).map(sessionRow)
      : [el("span", "empty", "No agent sessions in the last 12 hours.")]),
  );
  list.scrollTop = scroll;
}

async function renderAlerts(): Promise<void> {
  const history = (await api.alertHistory().catch(() => null)) ?? [];
  $("alerts-clear").hidden = history.length === 0;
  $("alerts-list").replaceChildren(
    ...(history.length
      ? history.map((a) => {
          const row = el("div", "agent-row");
          const mark = el("i", `alert-dot kind-${a.kind}`);
          const body = el("div", "agent-body");
          body.append(el("span", "agent-title", a.title), el("span", "agent-sub", a.detail));
          row.append(mark, body, el("span", "agent-state", fmtAgo(a.ts)));
          return row;
        })
      : [el("span", "empty", "Finished agents, timers and downloads are listed here.")]),
  );
}

// ---------- permission requests ----------

const ACTIONS: Record<string, string> = {
  Bash: "run a command",
  PowerShell: "run a command",
  Write: "write a file",
  Edit: "edit a file",
  WebFetch: "open a web page",
  WebSearch: "search the web",
};

/** Shows the oldest request in place of the tab's usual content. */
function renderAsk(): void {
  const r = requests[0];
  const box = $("ask");
  $("island").classList.toggle("asking", !!r);
  box.hidden = !r;
  if (!r || box.dataset.id === `${r.id}/${requests.length}`) return;
  box.dataset.id = `${r.id}/${requests.length}`;

  $("ask-logo").replaceChildren(...logo("claude", "").childNodes);
  $("ask-title").textContent = `Claude wants to ${ACTIONS[r.tool] ?? `use ${r.tool}`}`;
  $("ask-sub").textContent =
    requests.length > 1 ? `${r.project} · 1 of ${requests.length}` : r.project;
  $("ask-detail").textContent = r.detail;
  $("ask-detail").scrollTop = 0;
  $("ask-error").textContent = r.complete ? "" : "Too long to review here";
  $("ask-allow").hidden = !r.complete;
  // A request that slides into place must not catch a click meant for the
  // one before it.
  const buttons = [$<HTMLButtonElement>("ask-allow"), $<HTMLButtonElement>("ask-deny")];
  buttons.forEach((b) => (b.disabled = true));
  setTimeout(() => buttons.forEach((b) => (b.disabled = false)), 400);
}

function applyRequests(list: AgentRequest[]): void {
  requests = list;
  updatePill();
  renderAsk();
}

async function answer(allow: boolean): Promise<void> {
  const r = requests[0];
  if (!r) return;
  try {
    await api.answerRequest(r.id, allow);
    applyRequests(requests.filter((x) => x.id !== r.id));
    if (!requests.length) void api.collapseNow();
  } catch (err) {
    $("ask-error").textContent = String(err);
  }
}

function setupRequests(): void {
  void listen<AgentRequest[]>("agents://requests", ({ payload }) => applyRequests(payload));
  void api.agentRequests().then((list) => list && applyRequests(list)).catch(() => {});
  $("ask-allow").addEventListener("click", () => void answer(true));
  $("ask-deny").addEventListener("click", () => void answer(false));
  $("ask-open").addEventListener("click", () => {
    const s = sessions.find((x) => x.id === requests[0]?.sessionId);
    if (s) void jump(s);
  });
  // Opening the notch while something waits goes straight to it.
  onOpen(() => requests.length && currentTab() !== "agents" && showTab("agents"));
}

// ---------- wiring ----------

function render(): void {
  if (view === "usage") renderCards();
  else if (view === "sessions") renderSessions();
  else void renderAlerts();
}

function setView(next: View): void {
  view = next;
  document.querySelectorAll<HTMLElement>("#agents-view [data-view]").forEach((b) => {
    b.classList.toggle("active", b.dataset.view === view);
  });
  document.querySelectorAll<HTMLElement>(".agents-view").forEach((n) => {
    n.hidden = n.dataset.view !== view;
  });
  render();
}

async function loadUsage(force = false): Promise<void> {
  if (loading || (!force && Date.now() - usageAt < USAGE_EVERY_MS)) return;
  loading = true;
  try {
    usage = await api.agentsUsage();
    usageAt = Date.now();
  } catch (err) {
    console.error("[agents] usage failed:", err);
  }
  loading = false;
  if (view === "usage") renderCards();
}

function updatePill(): void {
  // An open request counts even if its session does not report waiting.
  const tool = requests.length
    ? "claude"
    : sessions.find((s) => s.status === "waiting")?.tool;
  setAgentsActivity(
    sessions.filter((s) => s.status === "running"),
    tool ? `${TOOL_NAMES[tool]} needs you` : null,
  );
}

function apply(list: AgentSession[]): void {
  sessions = list;
  const running = list.filter((s) => s.status === "running");
  updatePill();
  for (const id of ["agents-badge", "sessions-badge"]) {
    $(id).hidden = running.length === 0;
    $(id).textContent = String(running.length);
  }
  if (visible()) render();
}

export function setupAgents(): void {
  void listen<AgentSession[]>("agents://live", ({ payload }) => apply(payload));
  void api.agentsLive().then((list) => list && apply(list)).catch(() => {});

  document.querySelectorAll<HTMLButtonElement>("#agents-view [data-view]").forEach((b) =>
    b.addEventListener("click", () => setView(b.dataset.view as View)),
  );
  $("alerts-clear").addEventListener("click", () => {
    void api.alertHistoryClear().then(renderAlerts);
  });
  void listen("notch://notice", () => visible() && view === "recent" && void renderAlerts());
  document.addEventListener("limits-changed", () => renderCards());

  const show = (): void => {
    render();
    void loadUsage();
    void loadClaude();
  };
  onTab((tab) => tab === "agents" && show());
  onOpen(() => currentTab() === "agents" && show());
  // Clicking an agent alert on the pill lands on this tab.
  document.addEventListener("show-agents", () => showTab("agents"));

  // Elapsed times tick while the tab is on screen; usage moves by the minute.
  let ticks = 0;
  setInterval(() => {
    if (!visible()) return;
    ticks++;
    if (view === "sessions") renderSessions();
    else if (view === "usage" && ticks % 30 === 0) renderCards();
    void loadUsage();
    void loadClaude();
  }, 1000);

  setupRequests();
  setView("usage");
}
