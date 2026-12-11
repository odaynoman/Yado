import { ICONS } from "./icons";
import { showPage } from "./island";
import {
  addTask,
  deleteTask,
  getTasks,
  refreshTasks,
  setTaskDone,
  subscribeTasks,
  updateTask,
} from "./tasksStore";
import type { Task } from "./types";

const $ = (id: string): HTMLElement => document.getElementById(id)!;

type Mode = "day" | "unscheduled" | "done";

const state = {
  viewMonth: new Date(),
  selectedDay: todayStr(),
  mode: "day" as Mode,
};

function todayStr(): string {
  const d = new Date();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${d.getFullYear()}-${m}-${day}`;
}

function fmtDateLocal(d: Date): string {
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${d.getFullYear()}-${m}-${day}`;
}

function fmtDuration(min: number | null): string {
  return min === null ? "estimate" : `${min}m`;
}

function fmtDayLabel(date: string): string {
  const d = new Date(`${date}T12:00:00`);
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

/* ============================ calendar ============================ */

function renderCalendar(): void {
  const grid = $("cal-days");
  grid.innerHTML = "";
  const { viewMonth, selectedDay } = state;

  $("cal-title").textContent = viewMonth.toLocaleDateString(undefined, {
    month: "long",
    year: "numeric",
  });

  const year = viewMonth.getFullYear();
  const month = viewMonth.getMonth();
  const first = new Date(year, month, 1);
  const daysInMonth = new Date(year, month + 1, 0).getDate();
  const pad = (first.getDay() + 6) % 7; // Monday-first offset
  const leadDays = pad === 0 ? 7 : pad;
  const total = Math.ceil((leadDays + daysInMonth) / 7) * 7;

  for (let i = 0; i < total; i++) {
    const d = new Date(year, month, 1 - leadDays + i);
    const cell = document.createElement("button");
    const date = fmtDateLocal(d);
    cell.className = "cal-day";
    if (d.getMonth() !== month) cell.classList.add("muted");
    if (date === todayStr()) cell.classList.add("today");
    if (date === selectedDay) cell.classList.add("selected");
    cell.textContent = String(d.getDate());
    cell.title = d.toLocaleDateString();
    cell.addEventListener("click", () => {
      state.selectedDay = date;
      state.viewMonth = new Date(d.getFullYear(), d.getMonth(), 1);
      renderCalendar();
      renderList();
    });
    grid.appendChild(cell);
  }
}

function setupCalendar(): void {
  $("cal-prev").addEventListener("click", () => {
    state.viewMonth = new Date(state.viewMonth.getFullYear(), state.viewMonth.getMonth() - 1, 1);
    renderCalendar();
  });
  $("cal-next").addEventListener("click", () => {
    state.viewMonth = new Date(state.viewMonth.getFullYear(), state.viewMonth.getMonth() + 1, 1);
    renderCalendar();
  });
  $("cal-today").addEventListener("click", () => {
    state.viewMonth = new Date();
    state.selectedDay = todayStr();
    renderCalendar();
    renderList();
  });
}

/* ============================ task list ============================ */

function taskRow(t: Task, overdue = false): HTMLElement {
  const row = document.createElement("div");
  row.className = "trow";

  const circle = document.createElement("button");
  circle.className = "task-circle";
  circle.title = "Complete";
  circle.addEventListener("click", () => void setTaskDone(t.id, true));

  const body = document.createElement("div");
  body.className = "task-body";
  const title = document.createElement("span");
  title.className = "task-title";
  title.textContent = t.title;
  body.appendChild(title);
  if (t.notes?.trim()) {
    const notes = document.createElement("span");
    notes.className = "task-notes";
    notes.textContent = t.notes;
    body.appendChild(notes);
  }

  const dueChip = document.createElement("button");
  dueChip.className = "chip" + (overdue ? " overdue" : "");
  dueChip.title = "Click to reschedule";
  dueChip.textContent = overdue
    ? "overdue"
    : t.due_date
      ? fmtDayLabel(t.due_date)
      : "no date";
  dueChip.addEventListener("click", () => {
    document.dispatchEvent(
      new CustomEvent("schedule-request", {
        detail: { id: t.id, title: t.title, due_date: t.due_date },
      }),
    );
  });

  const durationChip = document.createElement("button");
  durationChip.className = "chip";
  durationChip.title = "Click to set any duration";
  durationChip.textContent = fmtDuration(t.duration_min);
  durationChip.addEventListener("click", () => {
    document.dispatchEvent(
      new CustomEvent("duration-request", {
        detail: { id: t.id, title: t.title, minutes: t.duration_min },
      }),
    );
  });

  const play = document.createElement("button");
  play.className = "task-play";
  play.title = "Start focus";
  play.innerHTML = ICONS.play;
  play.addEventListener("click", () => {
    document.dispatchEvent(
      new CustomEvent("focus-request", {
        detail: { title: t.title, minutes: t.duration_min },
      }),
    );
  });

  const edit = document.createElement("button");
  edit.className = "task-del";
  edit.title = "Edit";
  edit.innerHTML = ICONS.edit;
  edit.addEventListener("click", () => renderEdit(row, t));

  const del = document.createElement("button");
  del.className = "task-del";
  del.title = "Delete";
  del.innerHTML = ICONS.trash;
  del.addEventListener("click", () => void deleteTask(t.id));

  row.append(circle, body, dueChip, durationChip, edit, del, play);
  return row;
}

function doneRow(t: Task): HTMLElement {
  const row = document.createElement("div");
  row.className = "trow done";

  const circle = document.createElement("button");
  circle.className = "task-circle filled";
  circle.title = "Reopen";
  circle.addEventListener("click", () => void setTaskDone(t.id, false));

  const body = document.createElement("div");
  body.className = "task-body";
  const title = document.createElement("span");
  title.className = "task-title";
  title.textContent = t.title;
  body.appendChild(title);

  const del = document.createElement("button");
  del.className = "task-del";
  del.title = "Delete";
  del.innerHTML = ICONS.trash;
  del.addEventListener("click", () => void deleteTask(t.id));

  row.append(circle, body, del);
  return row;
}

/** The calendar day a task was completed on. */
function doneDay(t: Task): string {
  return t.done_ts ? fmtDateLocal(new Date(t.done_ts * 1000)) : (t.due_date ?? "");
}

function relativeDay(date: string): string {
  const yesterday = new Date();
  yesterday.setDate(yesterday.getDate() - 1);
  if (date === todayStr()) return "Today";
  if (date === fmtDateLocal(yesterday)) return "Yesterday";
  return date ? fmtDayLabel(date) : "Earlier";
}

function header(text: string): HTMLElement {
  const node = document.createElement("span");
  node.className = "done-header";
  node.textContent = text;
  return node;
}

/** Re-renders the list purely from the store — no fetching here.
 *
 *  An open task shows on the day it is due, and today also collects the
 *  overdue ones. A finished task shows only on the day it was finished;
 *  the Done view keeps the history, newest first. */
function renderList(): void {
  const all = getTasks();
  const today = todayStr();
  const { mode, selectedDay } = state;
  const open = all.filter((t) => !t.done);
  const finished = all
    .filter((t) => t.done)
    .sort((a, b) => (b.done_ts ?? 0) - (a.done_ts ?? 0));

  $("t-open-count").textContent = `${open.length} open`;
  $("t-list-title").textContent =
    mode === "day" ? relativeDay(selectedDay) : mode === "done" ? "Completed" : "Unscheduled";

  const list = $("t-list");
  list.innerHTML = "";
  const empty = (text: string): void => {
    const node = document.createElement("span");
    node.className = "empty";
    node.textContent = text;
    list.appendChild(node);
  };

  if (mode === "done") {
    if (!finished.length) empty("Nothing completed in the last 60 days");
    let day: string | null = null;
    for (const t of finished) {
      if (doneDay(t) !== day) {
        day = doneDay(t);
        list.appendChild(header(relativeDay(day)));
      }
      list.appendChild(doneRow(t));
    }
    return;
  }

  const isOverdue = (t: Task): boolean => !!t.due_date && t.due_date < today;
  const visible =
    mode === "day"
      ? open.filter(
          (t) => t.due_date === selectedDay || (selectedDay === today && isOverdue(t)),
        )
      : open.filter((t) => t.due_date === null);
  const done =
    mode === "day"
      ? finished.filter((t) => doneDay(t) === selectedDay)
      : finished.filter((t) => t.due_date === null && doneDay(t) === today);

  for (const t of visible) list.appendChild(taskRow(t, isOverdue(t)));
  if (!visible.length && !done.length) {
    empty(
      mode === "unscheduled"
        ? "Nothing unscheduled"
        : selectedDay < today
          ? "Nothing was completed this day"
          : "Nothing scheduled this day",
    );
  }
  if (done.length) {
    list.appendChild(header(`Done · ${done.length}`));
    for (const t of done) list.appendChild(doneRow(t));
  }
}

function renderEdit(row: HTMLElement, t: Task): void {
  row.classList.add("editing");
  row.innerHTML = "";
  let pendingDue = t.due_date;

  const fields = document.createElement("div");
  fields.className = "edit-fields";

  const titleInput = document.createElement("input");
  titleInput.value = t.title;
  titleInput.placeholder = "Task title";

  const notesInput = document.createElement("input");
  notesInput.value = t.notes ?? "";
  notesInput.placeholder = "Notes (optional)";

  const dueRow = document.createElement("div");
  dueRow.className = "edit-due-row";
  const dueLabel = document.createElement("span");
  dueLabel.className = "edit-due-label";
  const setDueLabel = (): void => {
    dueLabel.textContent = pendingDue
      ? `Scheduled: ${fmtDayLabel(pendingDue)}`
      : "Not scheduled";
  };
  setDueLabel();

  const dueBtn = (label: string, due: string | null): HTMLButtonElement => {
    const b = document.createElement("button");
    b.className = "mini-btn";
    b.textContent = label;
    b.addEventListener("click", () => {
      pendingDue = due;
      setDueLabel();
    });
    return b;
  };
  const tomorrow = new Date();
  tomorrow.setDate(tomorrow.getDate() + 1);
  dueRow.append(
    dueBtn("Today", todayStr()),
    dueBtn("Tomorrow", fmtDateLocal(tomorrow)),
    dueBtn("No date", null),
    dueLabel,
  );

  const actions = document.createElement("div");
  actions.className = "edit-actions";

  const save = document.createElement("button");
  save.className = "mini-btn primary";
  save.textContent = "Save";

  const cancel = document.createElement("button");
  cancel.className = "mini-btn";
  cancel.textContent = "Cancel";

  const submit = (): void => {
    const title = titleInput.value.trim();
    if (!title) return;
    void updateTask(t.id, {
      title,
      notes: notesInput.value.trim() || null,
      due_date: pendingDue,
    });
  };

  save.addEventListener("click", submit);
  cancel.addEventListener("click", () => renderList());
  titleInput.addEventListener("keydown", (e) => e.key === "Enter" && submit());
  notesInput.addEventListener("keydown", (e) => e.key === "Enter" && submit());
  titleInput.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      renderList();
    }
  });

  actions.append(save, cancel);
  fields.append(titleInput, notesInput, dueRow, actions);
  row.append(fields);
  titleInput.focus();
  titleInput.select();
}

/* ============================ add form ============================ */

function resetAddForm(): void {
  ($("t-title") as HTMLInputElement).value = "";
  ($("t-notes") as HTMLInputElement).value = "";
  $("t-notes-row").hidden = true;
  ($("t-title") as HTMLInputElement).blur();
}

function setupAddForm(): void {
  const title = $("t-title") as HTMLInputElement;
  const notes = $("t-notes") as HTMLInputElement;

  title.addEventListener("focus", () => ($("t-notes-row").hidden = false));
  document.addEventListener("click", (e) => {
    if (!(e.target as HTMLElement).closest(".tadd")) $("t-notes-row").hidden = true;
  });

  const submit = (): void => {
    const t = title.value.trim();
    if (!t) return;
    void addTask({
      title: t,
      notes: notes.value.trim() || null,
      due_date:
        state.mode === "unscheduled"
          ? null
          : state.mode === "day"
            ? state.selectedDay
            : todayStr(),
      duration_min: null,
    });
    resetAddForm();
  };
  title.addEventListener("keydown", (e) => e.key === "Enter" && submit());
  notes.addEventListener("keydown", (e) => e.key === "Enter" && submit());
  $("t-add").addEventListener("click", submit);
  $("t-cancel").addEventListener("click", resetAddForm);
}

/* ============================ setup ============================ */

export function setupTasksPage(): void {
  setupCalendar();
  setupAddForm();

  $("t-focus").addEventListener("click", () => {
    document.dispatchEvent(
      new CustomEvent("focus-request", {
        detail: { title: "Focus session", minutes: 25 },
      }),
    );
  });

  // A day picked on the Home calendar opens here.
  document.addEventListener("open-day", (e) => {
    const date = (e as CustomEvent<string>).detail;
    const d = new Date(`${date}T12:00:00`);
    state.selectedDay = date;
    state.viewMonth = new Date(d.getFullYear(), d.getMonth(), 1);
    state.mode = "day";
    document
      .querySelectorAll<HTMLButtonElement>("#t-mode .seg-btn")
      .forEach((x) => x.classList.toggle("active", x.dataset.mode === "day"));
    renderCalendar();
    renderList();
    showPage("tasks");
  });

  document.querySelectorAll<HTMLButtonElement>("#t-mode .seg-btn").forEach((b) =>
    b.addEventListener("click", () => {
      const mode = (b.dataset.mode as Mode) ?? "day";
      if (mode === state.mode) return;
      state.mode = mode;
      document
        .querySelectorAll<HTMLButtonElement>("#t-mode .seg-btn")
        .forEach((x) => x.classList.toggle("active", x === b));
      renderList();
    }),
  );

  // The store is the single source of truth: re-render on any change,
  // wherever it came from (this page, Home, ...).
  subscribeTasks(renderList);

  renderCalendar();
  renderList();
  followMidnight();
}

/** The notch runs for days, so "today" has to move on with the clock. */
function followMidnight(): void {
  let today = todayStr();
  const check = (): void => {
    const now = todayStr();
    if (now === today) return;
    if (state.selectedDay === today) {
      state.selectedDay = now;
      state.viewMonth = new Date();
    }
    today = now;
    renderCalendar();
    // Re-renders every subscriber, Home's calendar and agenda included.
    void refreshTasks();
  };
  setInterval(check, 30_000);
  // Timers pause while the PC sleeps; catch up as soon as the notch is used.
  document.addEventListener("pointerenter", check, true);
}
