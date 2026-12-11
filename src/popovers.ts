//! Small dialogs opened from task rows: reschedule and time estimate.

import { pin } from "./island";
import { updateTask } from "./tasksStore";
import { $, dateKey } from "./util";

function open(id: string): void {
  $(id).hidden = false;
  pin("overlay", true);
}

function close(id: string): void {
  $(id).hidden = true;
  pin("overlay", false);
}

function setupSchedule(): void {
  let taskId = 0;
  const date = $<HTMLInputElement>("schedule-date");

  document.addEventListener("schedule-request", (e) => {
    const { id, title, due_date } = (
      e as CustomEvent<{ id: number; title: string; due_date: string | null }>
    ).detail;
    taskId = id;
    $("schedule-task").textContent = title;
    date.value = due_date ?? dateKey();
    open("schedule-overlay");
  });

  $("schedule-today").addEventListener("click", () => (date.value = dateKey()));
  $("schedule-tomorrow").addEventListener("click", () => {
    const d = new Date();
    d.setDate(d.getDate() + 1);
    date.value = dateKey(d);
  });
  $("schedule-none").addEventListener("click", () => (date.value = ""));
  $("schedule-apply").addEventListener("click", () => {
    void updateTask(taskId, { due_date: date.value || null });
    close("schedule-overlay");
  });
  $("schedule-cancel").addEventListener("click", () => close("schedule-overlay"));
}

function setupEstimate(): void {
  let taskId = 0;
  const input = $<HTMLInputElement>("estimate-input");
  const apply = (): void => {
    const min = Math.round(Number(input.value));
    void updateTask(taskId, { duration_min: min > 0 ? min : null });
    close("estimate-overlay");
  };

  document.addEventListener("duration-request", (e) => {
    const { id, title, minutes } = (
      e as CustomEvent<{ id: number; title: string; minutes: number | null }>
    ).detail;
    taskId = id;
    $("estimate-task").textContent = title;
    input.value = String(minutes ?? 25);
    open("estimate-overlay");
  });
  $("estimate-apply").addEventListener("click", apply);
  input.addEventListener("keydown", (e) => e.key === "Enter" && apply());
  $("estimate-cancel").addEventListener("click", () => close("estimate-overlay"));
}

export function setupPopovers(): void {
  setupSchedule();
  setupEstimate();
  document.querySelectorAll<HTMLElement>(".overlay").forEach((o) =>
    o.addEventListener("click", (e) => e.target === o && close(o.id)),
  );
}
