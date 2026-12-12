//! Notes tab: a list of notes beside a light editor with checklists,
//! bullets and headings. Everything stays in this app's local storage.

import { icon } from "./icons";
import { onOpen, onTab } from "./island";
import { type Block, type BlockType, lineOf, parse, parseLine, serialize } from "./noteText";
import { $, el, fmtAgo } from "./util";

interface Note {
  id: string;
  text: string;
  pinned: boolean;
  /** Unix ms. */
  updated: number;
}

const KEY = "yado.notes.v2";
/** The single scratchpad earlier versions kept. */
const OLD_KEY = "yado.notes";

let notes: Note[] = [];
let currentId = "";
let blocks: Block[] = [];
let query = "";
let undo: { note: Note; timer: number } | null = null;

const newNote = (text = ""): Note => ({
  id: `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`,
  text,
  pinned: false,
  updated: Date.now(),
});

const current = (): Note => notes.find((n) => n.id === currentId)!;
const save = (): void => localStorage.setItem(KEY, JSON.stringify(notes));

function load(): void {
  try {
    notes = JSON.parse(localStorage.getItem(KEY) ?? "[]") as Note[];
  } catch {
    notes = [];
  }
  if (localStorage.getItem(KEY) === null) {
    const old = localStorage.getItem(OLD_KEY);
    if (old?.trim()) notes = [newNote(old)];
  }
  if (!notes.length) notes = [newNote()];
  currentId = sorted()[0].id;
}

const sorted = (): Note[] =>
  [...notes].sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updated - a.updated);

const titleOf = (n: Note): string =>
  parse(n.text).find((b) => b.text.trim())?.text.trim() || "New note";

function previewOf(n: Note): string {
  const lines = parse(n.text).filter((b) => b.text.trim());
  return lines[1]?.text.trim() ?? "";
}

// ---------- list ----------

function renderList(): void {
  const q = query.toLowerCase();
  const shown = sorted().filter((n) => !q || n.text.toLowerCase().includes(q));
  $("notes-list").replaceChildren(
    ...(shown.length
      ? shown.map((n) => {
          const row = el("button", n.id === currentId ? "note-item active" : "note-item");
          const title = el("span", "note-title");
          if (n.pinned) title.insertAdjacentHTML("beforeend", icon("pin", 10));
          title.append(titleOf(n));
          const sub = el("span", "note-sub", previewOf(n) || fmtAgo(Math.floor(n.updated / 1000)));
          row.append(title, sub);
          row.addEventListener("click", () => open(n.id));
          return row;
        })
      : [el("span", "empty", "No matching notes.")]),
  );
}

function renderFoot(): void {
  const foot = $("note-foot");
  if (undo) {
    const button = el("button", "note-undo", "Undo");
    button.addEventListener("click", restore);
    foot.replaceChildren(el("span", "", "Note deleted"), button);
    return;
  }
  const todos = blocks.filter((b) => b.type === "todo" && b.text.trim());
  const parts = [`Edited ${fmtAgo(Math.floor(current().updated / 1000))}`];
  if (todos.length) parts.push(`${todos.filter((b) => b.done).length} of ${todos.length} done`);
  foot.replaceChildren(el("span", "", parts.join(" · ")));
  $("note-pin").classList.toggle("on", current().pinned);
}

/** Saves the editor into the current note. */
function commit(): void {
  const note = current();
  const text = serialize(blocks);
  if (text !== note.text) {
    note.text = text;
    note.updated = Date.now();
    save();
  }
  renderList();
  renderFoot();
}

// ---------- editor ----------

const inputs = (): HTMLTextAreaElement[] =>
  Array.from($("note-blocks").querySelectorAll("textarea"));

function fit(area: HTMLTextAreaElement): void {
  area.style.height = "0";
  area.style.height = `${area.scrollHeight}px`;
}

function focusBlock(index: number, caret?: number): void {
  const area = inputs()[Math.max(0, Math.min(index, blocks.length - 1))];
  if (!area) return;
  area.focus();
  const at = caret ?? area.value.length;
  area.setSelectionRange(at, at);
}

function renderBlocks(): void {
  const box = $("note-blocks");
  const scroll = box.scrollTop;
  box.replaceChildren(...blocks.map(blockRow));
  inputs().forEach(fit);
  box.scrollTop = scroll;
}

function blockRow(b: Block, i: number): HTMLElement {
  const row = el("div", `nb nb-${b.type}${b.done ? " done" : ""}`);
  if (b.type === "todo") {
    const tick = el("button", "nb-tick");
    tick.innerHTML = b.done ? icon("check", 10) : "";
    tick.setAttribute("role", "checkbox");
    tick.setAttribute("aria-checked", String(b.done));
    tick.addEventListener("click", () => {
      b.done = !b.done;
      commit();
      renderBlocks();
    });
    row.append(tick);
  } else if (b.type === "bullet") {
    row.append(el("span", "nb-dot"));
  }
  const area = el("textarea");
  area.rows = 1;
  area.value = b.text;
  area.spellcheck = false;
  if (i === 0 && blocks.length === 1) {
    area.placeholder = 'Write something. "- " for a list, "[] " for a checkbox';
  }
  area.addEventListener("input", () => onInput(area, b, i));
  area.addEventListener("keydown", (e) => onKey(e, area, b, i));
  row.append(area);
  return row;
}

function onInput(area: HTMLTextAreaElement, b: Block, i: number): void {
  if (area.value.includes("\n")) {
    // Pasted lines become their own blocks.
    const [first, ...rest] = area.value.split(/\r?\n/);
    b.text = first;
    const added = rest.map(parseLine);
    blocks.splice(i + 1, 0, ...added);
    commit();
    renderBlocks();
    focusBlock(i + added.length);
    return;
  }
  b.text = area.value;
  // "- ", "[] " and "# " at the start of a plain line change its kind.
  if (b.type === "text" && /^([-*] |\[\] |# )/.test(b.text)) {
    const typed = parseLine(b.text);
    Object.assign(b, typed);
    commit();
    renderBlocks();
    focusBlock(i, 0);
    return;
  }
  fit(area);
  commit();
}

function onKey(e: KeyboardEvent, area: HTMLTextAreaElement, b: Block, i: number): void {
  if (e.isComposing) return;
  const start = area.selectionStart;
  const collapsed = start === area.selectionEnd;
  if (e.key === "Enter" && !e.shiftKey) {
    e.preventDefault();
    if (!b.text && b.type !== "text") {
      // Enter on an empty list line leaves the list.
      b.type = "text";
      b.done = false;
      commit();
      renderBlocks();
      focusBlock(i, 0);
      return;
    }
    const tail = b.text.slice(area.selectionEnd);
    b.text = b.text.slice(0, start);
    const next: BlockType = b.type === "heading" ? "text" : b.type;
    blocks.splice(i + 1, 0, { type: next, text: tail, done: false });
    commit();
    renderBlocks();
    focusBlock(i + 1, 0);
  } else if (e.key === "Backspace" && collapsed && start === 0) {
    if (b.type !== "text") {
      e.preventDefault();
      b.type = "text";
      b.done = false;
      commit();
      renderBlocks();
      focusBlock(i, 0);
    } else if (i > 0) {
      e.preventDefault();
      const at = blocks[i - 1].text.length;
      blocks[i - 1].text += b.text;
      blocks.splice(i, 1);
      commit();
      renderBlocks();
      focusBlock(i - 1, at);
    }
  } else if (e.key === "ArrowUp" && collapsed && start === 0 && i > 0) {
    e.preventDefault();
    focusBlock(i - 1);
  } else if (e.key === "ArrowDown" && collapsed && start === area.value.length && i < blocks.length - 1) {
    e.preventDefault();
    focusBlock(i + 1, 0);
  }
}

/** Turns the line being edited into a list, checkbox or heading, and back. */
function toggleType(type: BlockType): void {
  let i = inputs().indexOf(document.activeElement as HTMLTextAreaElement);
  if (i < 0) i = blocks.length - 1;
  const b = blocks[i];
  b.type = b.type === type ? "text" : type;
  b.done = false;
  commit();
  renderBlocks();
  focusBlock(i);
}

// ---------- notes ----------

/** Leaving a note that was never written in discards it. */
function dropIfEmpty(): void {
  if (notes.length > 1 && !current()?.text.trim()) {
    notes = notes.filter((n) => n.id !== currentId);
    save();
  }
}

function show(id: string): void {
  currentId = id;
  blocks = parse(current().text);
  $("note-blocks").scrollTop = 0;
  renderBlocks();
  renderList();
  renderFoot();
}

function open(id: string): void {
  if (id === currentId) return;
  dropIfEmpty();
  show(id);
}

function create(): void {
  query = "";
  $<HTMLInputElement>("notes-search").value = "";
  if (current().text.trim()) {
    const note = newNote();
    notes.push(note);
    save();
    show(note.id);
  }
  focusBlock(0);
}

function remove(): void {
  const note = current();
  if (!note.text.trim() && notes.length === 1) return;
  if (undo) clearTimeout(undo.timer);
  notes = notes.filter((n) => n !== note);
  if (!notes.length) notes = [newNote()];
  save();
  undo = note.text.trim()
    ? { note, timer: window.setTimeout(() => ((undo = null), renderFoot()), 6000) }
    : null;
  show(sorted()[0].id);
}

function restore(): void {
  if (!undo) return;
  clearTimeout(undo.timer);
  const { note } = undo;
  undo = null;
  dropIfEmpty();
  notes.push(note);
  save();
  show(note.id);
}

export function setupNotes(): void {
  load();
  $<HTMLInputElement>("notes-search").addEventListener("input", (e) => {
    query = (e.target as HTMLInputElement).value;
    renderList();
  });
  $("note-new").addEventListener("click", create);
  $("note-delete").addEventListener("click", remove);
  $("note-pin").addEventListener("click", () => {
    current().pinned = !current().pinned;
    save();
    renderList();
    renderFoot();
  });
  $("note-copy").addEventListener("click", () => {
    void navigator.clipboard.writeText(blocks.map(lineOf).join("\n"));
    $("note-copy").classList.add("on");
    setTimeout(() => $("note-copy").classList.remove("on"), 900);
  });
  document.querySelectorAll<HTMLButtonElement>("[data-block]").forEach((button) => {
    // Keep the caret in the line while its kind changes.
    button.addEventListener("pointerdown", (e) => e.preventDefault());
    button.addEventListener("click", () => toggleType(button.dataset.block as BlockType));
  });
  // Clicking the blank page writes on the last line.
  $("note-blocks").addEventListener("click", (e) => {
    if (e.target === e.currentTarget) focusBlock(blocks.length - 1);
  });

  show(currentId);
  // Line heights can only be measured while the tab is on screen.
  const refit = (): void => {
    requestAnimationFrame(() => (inputs().forEach(fit), renderFoot()));
  };
  onTab((tab) => tab === "notes" && refit());
  onOpen(refit);
}
