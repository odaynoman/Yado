//! File tray: drop files in, select, drag them back out.

import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { api } from "./api";
import { icon } from "./icons";
import { isExpanded, onCollapse, pin, showPage, showTab } from "./island";
import {
  getShelf,
  shelfAdd,
  shelfPrune,
  shelfRemove,
  shelfRestore,
  subscribeShelf,
  type ShelfItem,
} from "./shelfStore";
import { $, el, fmtBytes } from "./util";

const selected = new Set<string>();
const thumbs = new Map<string, Promise<string | null>>();
/** Set while our own drag is in flight, to ignore drops back onto us. */
let draggingOut = false;
let droppedOnSelf = false;

function thumb(path: string): Promise<string | null> {
  let p = thumbs.get(path);
  if (!p) {
    p = api.fileThumb(path).catch(() => null);
    thumbs.set(path, p);
  }
  return p;
}

function paintSelection(): void {
  document.querySelectorAll<HTMLElement>(".file").forEach((n) => {
    n.classList.toggle("selected", selected.has(n.dataset.path!));
  });
  $("tray-selection-actions").hidden = selected.size === 0;
  const total = getShelf().length;
  $("tray-title").textContent = selected.size
    ? `${selected.size} selected`
    : total === 1
      ? "1 item"
      : `${total} items`;
}

function tile(it: ShelfItem): HTMLElement {
  const node = el("div", "file");
  node.dataset.path = it.path;
  node.title = it.path;

  const art = el("div", "file-thumb");
  art.innerHTML = icon("file", 34);
  void thumb(it.path).then((url) => {
    if (!url) return;
    const img = el("img");
    img.src = url;
    img.alt = "";
    art.replaceChildren(img);
  });

  node.append(
    art,
    el("span", "file-name", it.name),
    el("span", "file-size", it.isDir ? "Folder" : fmtBytes(it.size)),
  );

  // Press and move more than 8px starts a native drag; otherwise it is
  // a click that selects.
  node.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    node.setPointerCapture(e.pointerId);
    const { clientX, clientY, ctrlKey, shiftKey } = e;
    const cleanup = (): void => {
      node.removeEventListener("pointermove", move);
      node.removeEventListener("pointerup", up);
      node.removeEventListener("pointercancel", cleanup);
    };
    const move = (ev: PointerEvent): void => {
      if (Math.hypot(ev.clientX - clientX, ev.clientY - clientY) <= 8) return;
      cleanup();
      void dragOut(selected.has(it.path) ? [...selected] : [it.path]);
    };
    const up = (): void => {
      cleanup();
      if (ctrlKey || shiftKey) {
        if (!selected.delete(it.path)) selected.add(it.path);
      } else {
        const only = selected.size === 1 && selected.has(it.path);
        selected.clear();
        if (!only) selected.add(it.path);
      }
      paintSelection();
    };
    node.addEventListener("pointermove", move);
    node.addEventListener("pointerup", up);
    node.addEventListener("pointercancel", cleanup);
  });
  node.addEventListener("dblclick", () => void api.openPath(it.path).catch(() => {}));

  return node;
}

/** Native OS drag; resolves when the user drops or cancels. */
async function dragOut(paths: string[]): Promise<void> {
  draggingOut = true;
  droppedOnSelf = false;
  pin("drag-out", true);
  try {
    const result = await api.startFileDrag(paths);
    if (result === "dropped" && !droppedOnSelf) shelfRemove(paths);
  } catch (err) {
    console.error("[tray] drag-out failed:", err);
  }
  draggingOut = false;
  pin("drag-out", false);
}

function render(): void {
  const items = getShelf();
  const present = new Set(items.map((i) => i.path));
  for (const p of selected) if (!present.has(p)) selected.delete(p);

  $("tray-grid").replaceChildren(...items.map(tile));
  $("tray-grid").hidden = items.length === 0;
  $("tray-empty").hidden = items.length > 0;
  $("tray-clear").hidden = items.length === 0;
  const badge = $("tray-badge");
  badge.hidden = items.length === 0;
  badge.textContent = String(items.length);
  paintSelection();
}

function setDropping(on: boolean): void {
  $("island").classList.toggle("dropping", on);
  pin("drop", on);
}

export function setupTray(): void {
  subscribeShelf(render);
  render();
  void shelfRestore();

  $("tray-clear").addEventListener("click", () => shelfRemove(getShelf().map((i) => i.path)));
  $("tray-remove").addEventListener("click", () => shelfRemove([...selected]));
  $("tray-open").addEventListener("click", () => {
    for (const p of selected) void api.openPath(p).catch(() => {});
  });
  $("tray-copy").addEventListener("click", () => {
    const button = $("tray-copy");
    void api
      .copyFiles([...selected])
      .then(() => (button.textContent = "Copied"))
      .catch(() => (button.textContent = "Failed"))
      .finally(() => setTimeout(() => (button.textContent = "Copy"), 1500));
  });
  $("tray-zip").addEventListener("click", () => {
    const button = $<HTMLButtonElement>("tray-zip");
    button.disabled = true;
    button.textContent = "Zipping…";
    const restore = (): void => {
      button.disabled = false;
      button.textContent = "Zip";
    };
    void api
      .zipFiles([...selected])
      .then(async (archive) => {
        await shelfAdd([archive]);
        selected.clear();
        selected.add(archive);
        paintSelection();
        restore();
      })
      .catch((err) => {
        console.error("[tray] zip failed:", err);
        button.textContent = "Failed";
        setTimeout(restore, 1500);
      });
  });
  $("tray-reveal").addEventListener("click", () => {
    const [first] = selected;
    if (first) void api.revealPath(first);
  });

  onCollapse(() => {
    selected.clear();
    paintSelection();
    setDropping(false);
  });

  void getCurrentWebviewWindow().onDragDropEvent(({ payload }) => {
    if (draggingOut) {
      if (payload.type === "drop") droppedOnSelf = true;
      return;
    }
    if (payload.type === "enter") {
      if (!isExpanded()) void api.expandNow();
      showPage("shelf");
      showTab("tray");
      setDropping(true);
    } else if (payload.type === "leave") {
      setDropping(false);
    } else if (payload.type === "drop") {
      setDropping(false);
      showTab("tray");
      void shelfAdd(payload.paths);
    }
  });
}

export { shelfPrune };
