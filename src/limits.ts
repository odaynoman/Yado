//! The user's own usage caps, and the time windows the rings measure.

import type { HourUsage } from "./types";

export interface Limits {
  /** Day Claude's week resets (0 = Sunday), or -1 if not set. */
  weekDay: number;
  weekHour: number;
  /** Caps in millions of tokens; null means "my busiest so far". */
  cap5h: number | null;
  capWeek: number | null;
}

const KEY = "yado.limits";
const HOUR = 3600;
const SESSION = 5 * HOUR;
const WEEK = 7 * 24 * HOUR;

export function getLimits(): Limits {
  const defaults: Limits = { weekDay: -1, weekHour: 0, cap5h: null, capWeek: null };
  try {
    return { ...defaults, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return defaults;
  }
}

export function setLimits(l: Limits): void {
  localStorage.setItem(KEY, JSON.stringify(l));
  document.dispatchEvent(new CustomEvent("limits-changed"));
}

/** Tokens that cost real quota: everything except cheap cache re-reads. */
export const fresh = (h: HourUsage): number => h.input + h.output + h.cacheWrite;

/**
 * Splits activity into 5-hour windows the way the tools count them: a
 * window opens (on the hour) with the first message after the last one
 * closed. `hours` must be oldest first.
 */
export function sessionWindows(
  hours: HourUsage[],
  now = Date.now() / 1000,
): { used: number; resetsAt: number | null; busiest: number } {
  const windows: { start: number; used: number }[] = [];
  for (const h of hours) {
    let w = windows[windows.length - 1];
    if (!w || h.hour >= w.start + SESSION) {
      w = { start: h.hour, used: 0 };
      windows.push(w);
    }
    w.used += fresh(h);
  }
  const last = windows[windows.length - 1];
  const open = last && now < last.start + SESSION;
  return {
    used: open ? last.used : 0,
    resetsAt: open ? last.start + SESSION : null,
    busiest: Math.max(0, ...windows.map((w) => w.used)),
  };
}

/**
 * This week's use. With a reset day set it is the real calendar window;
 * otherwise the last seven days, with no reset time to show.
 */
export function weekWindow(
  hours: HourUsage[],
  reset: { day: number; hour: number } | null,
  now = new Date(),
): { used: number; resetsAt: number | null; busiest: number } {
  let from = now.getTime() / 1000 - WEEK;
  let resetsAt: number | null = null;
  if (reset) {
    const start = new Date(now);
    start.setHours(reset.hour, 0, 0, 0);
    start.setDate(start.getDate() - ((start.getDay() - reset.day + 7) % 7));
    if (start > now) start.setDate(start.getDate() - 7);
    from = start.getTime() / 1000;
    const next = new Date(start);
    next.setDate(next.getDate() + 7);
    resetsAt = next.getTime() / 1000;
  }
  const used = hours.filter((h) => h.hour >= from).reduce((n, h) => n + fresh(h), 0);

  // Busiest seven days on record, by sliding a window over the history.
  let busiest = 0;
  let sum = 0;
  let tail = 0;
  for (const h of hours) {
    sum += fresh(h);
    while (hours[tail].hour <= h.hour - WEEK) sum -= fresh(hours[tail++]);
    busiest = Math.max(busiest, sum);
  }
  return { used, resetsAt, busiest };
}
