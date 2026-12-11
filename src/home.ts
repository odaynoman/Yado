//! Home: the month at a glance and what is due next.

import { icon } from "./icons";
import { addTask, getTasks, setTaskDone, subscribeTasks } from "./tasksStore";
import type { Task } from "./types";
import { $, dateKey, el } from "./util";

let month = new Date();

function renderMonth(): void {
  const grid = $("mini-month");
  const year = month.getFullYear();
  const m = month.getMonth();
  $("mini-title").textContent = month.toLocaleDateString(undefined, {
    month: "long",
    year: "numeric",
  });

  const busy = new Set(
    getTasks()
      .filter((t) => !t.done && t.due_date)
      .map((t) => t.due_date),
  );
  const lead = (new Date(year, m, 1).getDay() + 6) % 7; // Monday first
  const days = new Date(year, m + 1, 0).getDate();
  const cells = Math.ceil((lead + days) / 7) * 7;

  const nodes: HTMLElement[] = ["M", "T", "W", "T", "F", "S", "S"].map((d) => el("span", "wd", d));
  // Six-week months drop the weekday row spacing to still fit.
  grid.style.gridAutoRows = cells > 35 ? "14px" : "17px";
  for (let i = 0; i < cells; i++) {
    const d = new Date(year, m, 1 - lead + i);
    const key = dateKey(d);
    const b = el("button", "", String(d.getDate()));
    if (d.getMonth() !== m) b.classList.add("muted");
    if (key === dateKey()) b.classList.add("today");
    if (busy.has(key)) b.classList.add("has-task");
    b.addEventListener("click", () => {
      document.dispatchEvent(new CustomEvent("open-day", { detail: key }));
    });
    nodes.push(b);
  }
  grid.replaceChildren(...nodes);
}

function agendaRow(t: Task): HTMLElement {
  const row = el("div", "agenda-row");

  const circle = el("button", "task-circle");
  circle.title = "Complete";
  circle.addEventListener("click", () => void setTaskDone(t.id, true));

  const name = el("span", "name", t.title);

  const overdue = !!t.due_date && t.due_date < dateKey();
  const when = el("span", overdue ? "when overdue" : "when");
  if (overdue) when.textContent = "overdue";
  else if (t.due_date && t.due_date !== dateKey()) {
    when.textContent = new Date(`${t.due_date}T12:00:00`).toLocaleDateString(undefined, {
      month: "short",
      day: "numeric",
    });
  }

  const play = el("button", "ib small");
  play.title = "Focus on this";
  play.innerHTML = icon("play", 10);
  play.addEventListener("click", () => {
    document.dispatchEvent(
      new CustomEvent("focus-request", { detail: { title: t.title, minutes: t.duration_min } }),
    );
  });

  row.append(circle, name, when, play);
  return row;
}

function renderAgenda(): void {
  // Dated tasks first (oldest due first), then undated ones.
  const open = getTasks()
    .filter((t) => !t.done)
    .sort((a, b) => (a.due_date ?? "9999").localeCompare(b.due_date ?? "9999"));
  const list = $("agenda-list");
  list.replaceChildren(
    ...(open.length ? open.slice(0, 20).map(agendaRow) : [el("span", "empty", "Nothing to do")]),
  );
}

export function setupHome(): void {
  const shift = (by: number): void => {
    month = new Date(month.getFullYear(), month.getMonth() + by, 1);
    renderMonth();
  };
  $("mini-prev").addEventListener("click", () => shift(-1));
  $("mini-next").addEventListener("click", () => shift(1));

  const input = $<HTMLInputElement>("quick-input");
  const submit = (): void => {
    const title = input.value.trim();
    if (!title) return;
    input.value = "";
    void addTask({ title, notes: null, due_date: dateKey(), duration_min: null });
  };
  $("quick-add").addEventListener("click", submit);
  input.addEventListener("keydown", (e) => e.key === "Enter" && submit());

  subscribeTasks(() => {
    renderMonth();
    renderAgenda();
  });
  renderMonth();
  renderAgenda();
}

/** Jumps back to the current month; called when the island opens. */
export function resetMonth(): void {
  month = new Date();
  renderMonth();
}
