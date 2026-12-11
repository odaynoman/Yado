//! File tray contents. Items are references to files on disk (dropping
//! never moves anything), remembered across restarts. Entries whose file
//! has disappeared are dropped.

import { api } from "./api";
import { baseName } from "./util";

export interface ShelfItem {
  path: string;
  name: string;
  size: number;
  isDir: boolean;
}

const KEY = "yado.tray";
let items: ShelfItem[] = [];
const listeners = new Set<() => void>();

function emit(): void {
  localStorage.setItem(KEY, JSON.stringify(items.map((i) => i.path)));
  listeners.forEach((fn) => fn());
}

export function subscribeShelf(fn: () => void): void {
  listeners.add(fn);
}

export function getShelf(): ShelfItem[] {
  return items;
}

async function describe(paths: string[]): Promise<ShelfItem[]> {
  const info = await api.fileInfo(paths);
  return info
    .filter((f) => f.exists)
    .map((f) => ({ path: f.path, name: baseName(f.path), size: f.size, isDir: f.isDir }));
}

/** Adds files to the front; re-adding an item moves it there. */
export async function shelfAdd(paths: string[]): Promise<void> {
  const added = await describe(paths);
  const fresh = new Set(added.map((i) => i.path.toLowerCase()));
  items = [...added, ...items.filter((i) => !fresh.has(i.path.toLowerCase()))];
  emit();
}

export function shelfRemove(paths: string[]): void {
  const gone = new Set(paths);
  items = items.filter((i) => !gone.has(i.path));
  emit();
}

export async function shelfRestore(): Promise<void> {
  let saved: unknown = [];
  try {
    saved = JSON.parse(localStorage.getItem(KEY) ?? "[]");
  } catch {
    // A corrupt entry just means an empty tray.
  }
  if (Array.isArray(saved) && saved.length) await shelfAdd(saved as string[]);
}

/** Re-checks the disk so moved or deleted files leave the tray. */
export async function shelfPrune(): Promise<void> {
  if (!items.length) return;
  const next = await describe(items.map((i) => i.path));
  if (next.length !== items.length) {
    items = next;
    emit();
  }
}
