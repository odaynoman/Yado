export interface DayCount {
  date: string;
  count: number;
}

export interface AppCount {
  app: string;
  count: number;
}

export interface Stats {
  today: number;
  total: number;
  streak: number;
  heatmap: DayCount[];
  top_apps: AppCount[];
}

export interface Task {
  id: number;
  title: string;
  notes: string | null;
  due_date: string | null;
  duration_min: number | null;
  done: boolean;
  created_ts: number;
  done_ts: number | null;
}

export type TaskFilter = "day" | "unscheduled" | "open" | "recent" | "all";

export interface WidgetConfig {
  mode: "all" | "allowlist";
  apps: string[];
  watch_folders: string[] | null;
}

/** Payload emitted when a task's play button requests a focus session. */
export interface FocusRequest {
  title: string;
  minutes: number | null;
}

export type ClipKind = "text" | "link" | "color" | "files" | "image";

export interface Clip {
  id: number;
  kind: ClipKind;
  content: string;
  pinned: boolean;
  ts: number;
}

export interface FileInfo {
  path: string;
  exists: boolean;
  isDir: boolean;
  size: number;
}

export interface SystemStats {
  cpu: number;
  memory: number;
  battery: number | null;
  charging: boolean;
}

export interface MediaSnapshot {
  info: import("./mediaCard").MediaInfo | null;
  art: string | null;
}

export type AgentTool = "claude" | "codex" | "opencode" | "cursor" | "antigravity";

export interface AgentSession {
  id: string;
  tool: AgentTool;
  title: string;
  project: string;
  status: "running" | "waiting" | "idle";
  /** When the current status began, unix ms. */
  since: number;
  /** The agent's process, when the tool publishes it. */
  pid: number | null;
}

/** A permission Claude Code is asking for. */
export interface AgentRequest {
  id: string;
  sessionId: string;
  project: string;
  tool: string;
  /** Exactly what would run or be written. */
  detail: string;
  /** False when `detail` was cut: then it cannot be allowed from here. */
  complete: boolean;
  since: number;
}

/** Claude's plan limits, as its desktop app or Claude Code last had them. */
export interface ClaudeLimits {
  status: "ok" | "unavailable";
  windows: { label: string; usedPercent: number; resetsAt: string | null }[];
  /** Unix ms. */
  asOf: number;
  source: "app" | "code";
}

export interface HourUsage {
  /** Unix seconds at the start of the hour. */
  hour: number;
  input: number;
  output: number;
  cacheRead: number;
  cacheWrite: number;
  cost: number;
}

export interface ToolUsage {
  tool: AgentTool;
  hours: HourUsage[];
}

export interface AgentUsage {
  tools: ToolUsage[];
  /** Cursor records AI edits, not tokens. */
  cursor: { lastUsed: number; week: number; month: number };
  /** Unix ms; 0 if never. */
  antigravityLastUsed: number;
  /** Tools with data folders on this PC. */
  installed: AgentTool[];
  codexLimits: { windowMinutes: number; usedPercent: number; resetsAt: number | null }[];
}

export interface Alert {
  kind: "timer" | "agentDone" | "agentWaiting" | "download";
  title: string;
  detail: string;
  /** Unix seconds. */
  ts: number;
}

export interface Prefs {
  soundTimer: boolean;
  soundAgent: boolean;
  soundDownload: boolean;
  peek: boolean;
  agentAlerts: boolean;
  cursorAlerts: boolean;
  agentMinSecs: number;
}
