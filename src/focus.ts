//! Focus / break timer with a draggable minute ruler. The backend owns
//! the deadline (and rings it), so it fires on time even while this
//! window is hidden behind others; this file only draws the countdown.

import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { setTimerActivity } from "./pill";
import { showPage, showTab } from "./island";
import { $, el, fmtClock } from "./util";

type Kind = "focus" | "break";

const MIN = 1;
const MAX = 90;
const STEP_PX = 8;

interface Session {
  kind: Kind;
  title: string;
  totalSec: number;
  remainingSec: number;
  /** Wall-clock deadline keeps the countdown honest. */
  deadline: number;
  paused: boolean;
}

const minutes: Record<Kind, number> = { focus: 25, break: 5 };
let kind: Kind = "focus";
let task = "";
let session: Session | null = null;
let ticker: ReturnType<typeof setInterval> | undefined;

function render(): void {
  const running = session !== null;
  document.querySelectorAll<HTMLButtonElement>("#timer [data-kind]").forEach((b) => {
    b.classList.toggle("active", b.dataset.kind === (session?.kind ?? kind));
    b.disabled = running;
  });
  const shownMin = session ? session.remainingSec / 60 : minutes[kind];
  $("ruler-strip").style.transform = `translateX(${-shownMin * STEP_PX}px)`;
  $("timer-time").textContent = fmtClock(session ? session.remainingSec : minutes[kind] * 60);
  $("timer-start").textContent = !session ? "Start" : session.paused ? "Resume" : "Pause";
  $("timer-stop").hidden = !running;
  $("timer-task").textContent = session ? session.title : task;
  setTimerActivity(
    session
      ? {
          remainingSec: session.remainingSec,
          totalSec: session.totalSec,
          paused: session.paused,
          label: session.title || (session.kind === "focus" ? "Focus" : "Break"),
        }
      : null,
  );
}

function arm(s: Session | null): void {
  void api
    .timerArm(s?.kind ?? "focus", s?.title ?? "", s && !s.paused ? s.remainingSec : null)
    .catch(() => {});
}

function start(): void {
  const totalSec = minutes[kind] * 60;
  session = {
    kind,
    title: kind === "focus" ? task : "",
    totalSec,
    remainingSec: totalSec,
    deadline: Date.now() + totalSec * 1000,
    paused: false,
  };
  clearInterval(ticker);
  ticker = setInterval(tick, 250);
  arm(session);
  render();
}

function clear(): void {
  clearInterval(ticker);
  session = null;
  task = "";
  render();
}

function stop(): void {
  arm(null);
  clear();
}

function tick(): void {
  if (!session || session.paused) return;
  const left = Math.max(0, Math.ceil((session.deadline - Date.now()) / 1000));
  if (left === session.remainingSec) return;
  session.remainingSec = left;
  render();
}

function setMinutes(value: number): void {
  if (session) return;
  minutes[kind] = Math.max(MIN, Math.min(MAX, Math.round(value)));
  render();
}

function buildRuler(): void {
  const strip = $("ruler-strip");
  for (let m = 0; m <= MAX; m++) {
    const tick = el("div", m % 5 === 0 ? "tick major" : "tick");
    tick.style.left = `${m * STEP_PX}px`;
    if (m % 5 === 0) tick.appendChild(el("span", "", String(m)));
    strip.appendChild(tick);
  }

  const ruler = $("ruler");
  ruler.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      setMinutes(minutes[kind] + Math.sign(e.deltaY || e.deltaX));
    },
    { passive: false },
  );
  ruler.addEventListener("pointerdown", (e) => {
    if (session) return;
    ruler.setPointerCapture(e.pointerId);
    const startX = e.clientX;
    const startMin = minutes[kind];
    const move = (ev: PointerEvent): void => setMinutes(startMin - (ev.clientX - startX) / STEP_PX);
    const end = (): void => {
      ruler.removeEventListener("pointermove", move);
      ruler.removeEventListener("pointerup", end);
      ruler.removeEventListener("pointercancel", end);
    };
    ruler.addEventListener("pointermove", move);
    ruler.addEventListener("pointerup", end);
    ruler.addEventListener("pointercancel", end);
  });
}

export function setupFocus(): void {
  buildRuler();

  document.querySelectorAll<HTMLButtonElement>("#timer [data-kind]").forEach((b) =>
    b.addEventListener("click", () => {
      kind = b.dataset.kind as Kind;
      render();
    }),
  );
  $("timer-start").addEventListener("click", () => {
    if (!session) return start();
    if (session.paused) session.deadline = Date.now() + session.remainingSec * 1000;
    else session.remainingSec = Math.max(1, Math.ceil((session.deadline - Date.now()) / 1000));
    session.paused = !session.paused;
    arm(session);
    render();
  });
  $("timer-stop").addEventListener("click", stop);

  void listen<string>("timer://done", ({ payload }) => {
    kind = payload === "focus" ? "break" : "focus";
    clear();
  });

  // Play buttons on task rows start a focus session for that task.
  document.addEventListener("focus-request", (e) => {
    const { title, minutes: wanted } = (
      e as CustomEvent<{ title: string; minutes: number | null }>
    ).detail;
    clearInterval(ticker);
    session = null;
    kind = "focus";
    task = title;
    if (wanted) minutes.focus = Math.max(MIN, Math.min(MAX, wanted));
    start();
    showPage("shelf");
    showTab("home");
  });

  render();
}
