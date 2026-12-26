import { invoke } from "@tauri-apps/api/core";
import type {
  AgentRequest,
  AgentSession,
  ClaudeLimits,
  AgentUsage,
  Alert,
  AppCount,
  Clip,
  FileInfo,
  MediaSnapshot,
  Prefs,
  Stats,
  SystemStats,
  Task,
  TaskFilter,
  WidgetConfig,
} from "./types";

export interface AddTaskInput {
  title: string;
  notes: string | null;
  due_date: string | null;
  duration_min: number | null;
}

export interface SaveConfigInput {
  mode: string;
  apps: string[];
  watch_folders: string[] | null;
}

/** Typed wrappers around every backend command. */
export const api = {
  expandNow: () => invoke("expand_now"),
  collapseNow: () => invoke("collapse_now"),
  notchUnder: () => invoke<boolean>("notch_under"),
  setPin: (pin: boolean) => invoke("set_pin", { pin }),
  setIslandSize: (width: number, height: number) =>
    invoke("set_island_size", { width, height }),

  getStats: () => invoke<Stats>("get_stats"),
  recentApps: () => invoke<AppCount[]>("recent_apps"),
  logEvent: (appName: string, eventType: string, detail: string | null) =>
    invoke<number>("log_event", { appName, eventType, detail }),

  getConfig: () => invoke<WidgetConfig>("get_config"),
  saveConfig: (args: SaveConfigInput) => invoke("save_config", { args }),

  addTask: (input: AddTaskInput) =>
    invoke<Task>("add_task", {
      title: input.title,
      notes: input.notes,
      dueDate: input.due_date,
      durationMin: input.duration_min,
    }),
  listTasks: (filter: TaskFilter, day: string | null) =>
    invoke<Task[]>("list_tasks", { filter, day }),
  setTaskDone: (id: number, done: boolean) =>
    invoke("set_task_done", { id, done }),
  setTaskDuration: (id: number, duration_min: number | null) =>
    invoke("set_task_duration", { id, duration_min }),
  updateTask: (
    id: number,
    input: {
      title: string;
      notes: string | null;
      due_date: string | null;
      duration_min: number | null;
    },
  ) =>
    invoke("update_task", {
      id,
      title: input.title,
      notes: input.notes,
      dueDate: input.due_date,
      durationMin: input.duration_min,
    }),
  deleteTask: (id: number) => invoke("delete_task", { id }),

  revealPath: (path: string) => invoke("reveal_path", { path }),
  startFileDrag: (paths: string[]) =>
    invoke<string>("start_file_drag", { paths }),

  getAppIcon: (app: string) => invoke<string | null>("get_app_icon", { app }),
  autostartEnabled: () => invoke<boolean>("autostart_enabled"),
  autostartSet: (enable: boolean) => invoke("autostart_set", { enable }),

  mediaPlay: () => invoke("media_play"),
  mediaPause: () => invoke("media_pause"),
  mediaNext: () => invoke("media_next"),
  mediaPrev: () => invoke("media_prev"),
  mediaSeek: (positionSec: number) => invoke("media_seek", { positionSec }),
  mediaSnapshot: () => invoke<MediaSnapshot>("media_snapshot"),

  clipList: () => invoke<Clip[]>("clip_list"),
  clipCopy: (id: number) => invoke("clip_copy", { id }),
  clipPin: (id: number, pinned: boolean) => invoke("clip_pin", { id, pinned }),
  clipDelete: (id: number) => invoke("clip_delete", { id }),
  clipClear: () => invoke("clip_clear"),

  fileInfo: (paths: string[]) => invoke<FileInfo[]>("file_info", { paths }),
  fileThumb: (path: string) => invoke<string | null>("file_thumb", { path }),
  openPath: (path: string) => invoke("open_path", { path }),
  systemStats: () => invoke<SystemStats>("system_stats"),
  zipFiles: (paths: string[]) => invoke<string>("zip_files", { paths }),
  copyFiles: (paths: string[]) => invoke("copy_files", { paths }),

  getPrefs: () => invoke<Prefs>("get_prefs"),
  setPrefs: (prefs: Prefs) => invoke("set_prefs", { prefs }),
  testSound: () => invoke("test_sound"),
  /** `seconds: null` disarms. The backend owns the deadline. */
  timerArm: (kind: string, title: string, seconds: number | null) =>
    invoke("timer_arm", { kind, title, seconds }),
  setStayAwake: (on: boolean) => invoke("set_stay_awake", { on }),

  alertHistory: () => invoke<Alert[]>("alert_history"),
  alertHistoryClear: () => invoke("alert_history_clear"),

  agentRequests: () => invoke<AgentRequest[]>("agent_requests"),
  answerRequest: (id: string, allow: boolean) => invoke("answer_request", { id, allow }),
  claudeLinkState: () =>
    invoke<{ available: boolean; connected: boolean }>("claude_link_state"),
  claudeLinkSet: (on: boolean) => invoke("claude_link_set", { on }),
  agentsLive: () => invoke<AgentSession[]>("agents_live"),
  claudeLimits: () => invoke<ClaudeLimits>("claude_limits"),
  focusAgent: (tool: string, pid: number | null) => invoke<boolean>("focus_agent", { tool, pid }),
  agentsUsage: () => invoke<AgentUsage>("agents_usage"),
};
