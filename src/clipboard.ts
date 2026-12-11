//! Clipboard history: search, filter, click to copy again.

import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { icon } from "./icons";
import { onCollapse } from "./island";
import type { Clip, ClipKind } from "./types";
import { $, baseName, el, fmtAgo } from "./util";

const LABEL: Record<ClipKind, string> = {
  text: "Text",
  link: "Link",
  color: "Color",
  files: "Files",
  image: "Image",
};
/** Cards rendered at once; search reaches the rest. */
const SHOWN = 60;

let clips: Clip[] = [];
let filter: ClipKind | "all" = "all";
let query = "";

/** Black or white, whichever reads better on the swatch. */
function textOn(color: string): string {
  const probe = el("span");
  probe.style.color = color;
  document.body.appendChild(probe);
  const [r = 0, g = 0, b = 0] = (getComputedStyle(probe).color.match(/[\d.]+/g) ?? []).map(Number);
  probe.remove();
  return 0.299 * r + 0.587 * g + 0.114 * b > 150 ? "#000" : "#fff";
}

function body(c: Clip): HTMLElement {
  const node = el("div", "clip-body");
  if (c.kind === "image") {
    void api.fileThumb(c.content).then((url) => {
      if (!url) return;
      const img = el("img");
      img.src = url;
      img.alt = "Copied image";
      node.appendChild(img);
    });
    return node;
  }
  if (c.kind === "link") {
    try {
      const url = new URL(c.content.trim());
      const rest = url.pathname + url.search;
      node.append(
        el("strong", "", url.hostname.replace(/^www\./, "")),
        el("span", "", rest === "/" ? "" : rest),
      );
      return node;
    } catch {
      // Not parseable: show it as written.
    }
  }
  if (c.kind === "files") {
    node.textContent = c.content.split("\n").map(baseName).join("\n");
  } else {
    node.textContent = c.content.slice(0, 400).trim();
  }
  return node;
}

function card(c: Clip): HTMLElement {
  const node = el("div", `clip ${c.kind}${c.pinned ? " pinned" : ""}`);
  node.tabIndex = 0;
  node.setAttribute("role", "button");
  node.title = "Click to copy";
  if (c.kind === "color") {
    node.style.background = c.content.trim();
    node.style.color = textOn(c.content.trim());
  }

  const tools = el("div", "clip-tools");
  const pin = el("button", "ib pin");
  pin.title = c.pinned ? "Unpin" : "Pin";
  pin.innerHTML = icon("pin", 12);
  pin.addEventListener("click", async (e) => {
    e.stopPropagation();
    await api.clipPin(c.id, !c.pinned);
    await refresh();
  });
  const del = el("button", "ib del");
  del.title = "Delete";
  del.innerHTML = icon("x", 12);
  del.addEventListener("click", async (e) => {
    e.stopPropagation();
    await api.clipDelete(c.id);
    await refresh();
  });
  tools.append(pin, del);

  const foot = el("div", "clip-foot");
  foot.append(el("span", "", LABEL[c.kind]), el("span", "", fmtAgo(c.ts)));
  node.append(body(c), foot, tools);

  const copy = async (): Promise<void> => {
    try {
      await api.clipCopy(c.id);
      node.classList.add("copied");
      setTimeout(() => void refresh(), 1100);
    } catch (err) {
      console.error("[clipboard] copy failed:", err);
    }
  };
  node.addEventListener("click", () => void copy());
  node.addEventListener("keydown", (e) => e.key === "Enter" && void copy());
  return node;
}

function render(): void {
  document.querySelectorAll<HTMLElement>("#clip-filters [data-filter]").forEach((b) => {
    b.classList.toggle("active", b.dataset.filter === filter);
  });
  const q = query.toLowerCase();
  const visible = clips.filter(
    (c) =>
      (filter === "all" || c.kind === filter) &&
      // An image's content is a file name, which nobody searches for.
      (!q || (c.kind !== "image" && c.content.toLowerCase().includes(q))),
  );
  $("clip-grid").replaceChildren(
    ...(visible.length
      ? visible.slice(0, SHOWN).map(card)
      : [el("span", "empty", clips.length ? "No matches" : "Copy something and it shows up here")]),
  );
}

export async function refresh(): Promise<void> {
  clips = await api.clipList().catch(() => clips);
  render();
}

export function setupClipboard(): void {
  document.querySelectorAll<HTMLButtonElement>("#clip-filters [data-filter]").forEach((b) =>
    b.addEventListener("click", () => {
      filter = b.dataset.filter as ClipKind | "all";
      render();
    }),
  );
  const search = $<HTMLInputElement>("clip-search");
  search.addEventListener("input", () => {
    query = search.value.trim();
    render();
  });
  $("clip-clear").addEventListener("click", async () => {
    await api.clipClear();
    await refresh();
  });
  onCollapse(() => {
    search.value = "";
    query = "";
    render();
  });
  void listen("clip://changed", () => void refresh());
  void refresh();
}
