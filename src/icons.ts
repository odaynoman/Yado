/** One icon set: 24px grid, 1.8 stroke, round joins. */
const PATHS = {
  home: '<path d="M4 11l8-7 8 7"/><path d="M6 9.500V20h12V9.500"/>',
  tray: '<path d="M4 13l2.500-8h11L20 13v6H4z"/><path d="M4 13h5l1.500 2.500h3L15 13h5"/>',
  clipboard:
    '<rect x="6" y="5" width="12" height="16" rx="2.500"/><path d="M9.500 5V3.500h5V5"/><path d="M9.500 11h5M9.500 15h3.500"/>',
  checklist: '<rect x="3.500" y="5" width="6" height="6" rx="1.500"/><path d="M4.500 17l2 2 3.500-4M13 8h8M13 17h8"/>',
  heading: '<path d="M6 5v14M18 5v14M6 12h12"/>',
  copy: '<rect x="9" y="9" width="11" height="11" rx="2.500"/><path d="M15 5.500A2 2 0 0 0 13 4H6a2 2 0 0 0-2 2v7a2 2 0 0 0 1.500 2"/>',
  note: '<path d="M6 3h9l4 4v14H6z"/><path d="M14 3v5h5"/><path d="M9 13h7M9 17h5"/>',
  tasks: '<path d="M9 7h11M9 12h11M9 17h11"/><path d="M4 7h.01M4 12h.01M4 17h.01"/>',
  settings:
    '<path d="M4 8h9M18 8h2M4 16h2M11 16h9"/><circle cx="15.500" cy="8" r="2.500"/><circle cx="8.500" cy="16" r="2.500"/>',
  music: '<path d="M9 18V6l10-2v11.500"/><circle cx="6.500" cy="18" r="2.500"/><circle cx="16.500" cy="15.500" r="2.500"/>',
  x: '<path d="M6 6l12 12M18 6L6 18"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  left: '<path d="M14.500 6l-6 6 6 6"/>',
  right: '<path d="M9.500 6l6 6-6 6"/>',
  check: '<path d="M5 12.500l4.500 4.500L19 7.500"/>',
  download: '<path d="M12 4v11"/><path d="M7 10.500l5 5 5-5"/><path d="M5 20h14"/>',
  pin: '<path d="M9 4h6l-1 6 3 4H7l3-4z"/><path d="M12 14v6"/>',
  trash: '<path d="M4 7h16"/><path d="M9 7V4h6v3"/><path d="M6.500 7l1 13h9l1-13"/>',
  edit: '<path d="M16 4l4 4L9 19l-5 1 1-5z"/>',
  file: '<path d="M6 3h8l5 5v13H6z"/><path d="M13 3v6h6"/>',
  battery: '<rect x="3" y="8" width="16" height="9" rx="2.500"/><path d="M22 11v3"/><path d="M6.500 11v3"/>',
  bolt: '<path d="M13 3L5 14h6l-1 7 8-11h-6z"/>',
  agents: '<rect x="3" y="5" width="18" height="14" rx="3"/><path d="M7.500 10l2.500 2-2.500 2M12.500 14.500h4"/>',
  coffee: '<path d="M5 9h11v5a5 5 0 0 1-5 5h-1a5 5 0 0 1-5-5z"/><path d="M16 10h1.500a2.500 2.500 0 0 1 0 5H16"/><path d="M8.500 3v2.500M12.500 3v2.500"/>',
  bell: '<path d="M6 16V11a6 6 0 0 1 12 0v5l1.500 2h-15z"/><path d="M10 20.500h4"/>',
} as const;

const SOLID = {
  play: '<path d="M8 5.500v13l11-6.500z"/>',
  pause: '<rect x="6.500" y="5" width="4" height="14" rx="1.300"/><rect x="13.500" y="5" width="4" height="14" rx="1.300"/>',
  prev: '<path d="M11.500 6.500v11L3.500 12zM20.500 6.500v11L12.500 12z"/>',
  next: '<path d="M3.500 6.500v11l8-5.500zM12.500 6.500v11l8-5.500z"/>',
} as const;

export type IconName = keyof typeof PATHS | keyof typeof SOLID;

export function icon(name: IconName, size = 16): string {
  const open = `<svg width="${size}" height="${size}" viewBox="0 0 24 24" aria-hidden="true"`;
  if (name in SOLID) {
    return `${open} fill="currentColor">${SOLID[name as keyof typeof SOLID]}</svg>`;
  }
  return `${open} fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${PATHS[name as keyof typeof PATHS]}</svg>`;
}

/** Fills every `[data-icon]` placeholder in the static markup. */
export function hydrateIcons(): void {
  document.querySelectorAll<HTMLElement>("[data-icon]").forEach((el) => {
    const name = el.dataset.icon as IconName;
    const size = el.classList.contains("small") ? 13 : el.closest(".drop-zone, .media-empty") ? 26 : 15;
    el.innerHTML = icon(name, size);
  });
}

/** Strings used by the tasks page rows. */
export const ICONS = {
  play: icon("play", 11),
  pause: icon("pause", 11),
  trash: icon("trash", 13),
  edit: icon("edit", 13),
  plus: icon("plus", 12),
  check: icon("check", 13),
};
