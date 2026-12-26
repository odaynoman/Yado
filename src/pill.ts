//! The compact pill: shows whichever live activity matters most.
//! Priority: transient notice > focus timer > an agent waiting on you >
//! music > working agents > clock.

import { icon, type IconName } from "./icons";
import type { AgentSession } from "./types";
import { $, el, fmtClock } from "./util";

export interface TimerActivity {
  remainingSec: number;
  totalSec: number;
  paused: boolean;
  label: string;
}

export interface MediaActivity {
  title: string;
  playing: boolean;
  art: string | null;
}

export interface Notice {
  icon: IconName;
  tone: "green" | "danger" | "warm";
  text: string;
  detail: string;
}

let timer: TimerActivity | null = null;
let media: MediaActivity | null = null;
let notice: Notice | null = null;
let noticeTimeout: ReturnType<typeof setTimeout> | undefined;
let lowBattery: number | null = null;
let agents: AgentSession[] = [];
let waiting: string | null = null;
let rendered = "";

export function setTimerActivity(t: TimerActivity | null): void {
  timer = t;
  render();
}

export function setMediaActivity(m: MediaActivity | null): void {
  media = m;
  render();
}

/** The agent sessions working right now, and who is waiting on you, if any. */
export function setAgentsActivity(running: AgentSession[], needsYou: string | null): void {
  agents = running;
  waiting = needsYou;
  render();
}

export function setLowBattery(percent: number | null): void {
  lowBattery = percent;
  render();
}

export function showNotice(n: Notice, ms = 4500): void {
  notice = n;
  clearTimeout(noticeTimeout);
  noticeTimeout = setTimeout(() => {
    notice = null;
    render();
  }, ms);
  render();
}

function span(className: string, text: string): HTMLElement {
  return el("span", className, text);
}

function glyph(name: IconName, className: string): HTMLElement {
  const i = el("i", className);
  i.innerHTML = icon(name, 15);
  return i;
}

function bars(): HTMLElement {
  const b = el("span", "bars");
  b.innerHTML = "<span></span><span></span><span></span><span></span>";
  return b;
}

function clockText(): string {
  return new Date().toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
}

export function render(): void {
  // Skip DOM work when nothing visible changed, so animations keep running.
  const key = JSON.stringify([
    notice,
    timer,
    media?.playing ? [media.title, media.art?.length] : null,
    lowBattery,
    agents.map((a) => a.title),
    waiting,
    notice || timer ? "" : clockText(),
  ]);
  if (key === rendered) return;
  rendered = key;

  const left: HTMLElement[] = [];
  const right: HTMLElement[] = [];
  let mid = "";
  const progress = $("pill-progress");
  progress.hidden = true;

  if (notice) {
    left.push(glyph(notice.icon, `${notice.tone}-text`));
    mid = notice.text;
    right.push(span("dim", notice.detail));
  } else if (timer) {
    left.push(span("warm-text", fmtClock(timer.remainingSec)));
    mid = timer.paused ? "Paused" : timer.label;
    if (media?.playing) right.push(bars());
    progress.hidden = false;
    const done = 1 - timer.remainingSec / timer.totalSec;
    (progress.firstElementChild as HTMLElement).style.width = `${done * 100}%`;
  } else if (waiting) {
    left.push(glyph("bell", "warm-text"));
    mid = waiting;
  } else if (media?.playing) {
    if (media.art) {
      const img = el("img", "pill-art");
      img.src = media.art;
      img.alt = "";
      left.push(img);
    } else {
      left.push(glyph("music", "dim"));
    }
    mid = media.title;
    right.push(bars());
  } else if (agents.length) {
    left.push(span("", clockText()));
    mid = agents[0].title;
  } else {
    left.push(span("", clockText()));
    right.push(
      span("dim", new Date().toLocaleDateString(undefined, { weekday: "short", day: "numeric" })),
    );
  }

  if (agents.length && !notice) {
    const busy = span("pill-agents", "");
    busy.title = `${agents.length} agent${agents.length > 1 ? "s" : ""} working`;
    busy.append(el("i", "spinner"), span("", String(agents.length)));
    right.push(busy);
  }

  // The timer keeps the pill; the bell still shows beside it.
  if (waiting && timer && !notice) {
    const bell = glyph("bell", "warm-text");
    bell.title = waiting;
    right.push(bell);
  }

  if (lowBattery !== null && !notice) {
    right.push(span("danger-text", `${lowBattery}%`));
  }

  $("pill-left").replaceChildren(...left);
  $("pill-mid").textContent = mid;
  $("pill-right").replaceChildren(...right);
}
