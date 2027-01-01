function svg(inner: string, size = 14): string {
  return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${inner}</svg>`;
}

export const icons = {
  logo: (s = 16) => svg('<path d="M5 12C5 8.134 8.134 5 12 5S19 8.134 19 12"/><path d="M3.5 17.4C7.2 17.4 9.6 19.1 13.2 16.5C15.7 14.7 18.5 14.8 20.5 14.8"/>', s),
  grid: (s = 12) => svg('<rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/>', s),
  sidebarLeft: (s = 14) => svg('<rect x="3" y="4" width="18" height="16" rx="2"/><line x1="9" y1="4" x2="9" y2="20"/>', s),
  sidebarRight: (s = 14) => svg('<rect x="3" y="4" width="18" height="16" rx="2"/><line x1="15" y1="4" x2="15" y2="20"/>', s),
  palette: (s = 14) => svg('<circle cx="12" cy="12" r="9"/><circle cx="9" cy="10" r="1"/><circle cx="14" cy="9" r="1"/><circle cx="16" cy="13" r="1"/>', s),
  flow: (s = 14) => svg('<line x1="4" y1="7" x2="20" y2="7"/><line x1="7" y1="12" x2="17" y2="12"/><line x1="4" y1="17" x2="20" y2="17"/>', s),
  pip: (s = 14) => svg('<rect x="3" y="5" width="18" height="14" rx="2"/><rect x="12" y="11" width="7" height="6" rx="1"/>', s),
  fullscreen: (s = 14) => svg('<polyline points="15 3 21 3 21 9"/><polyline points="9 21 3 21 3 15"/><line x1="21" y1="3" x2="14" y2="10"/><line x1="3" y1="21" x2="10" y2="14"/>', s),
  diagnostics: (s = 14) => svg('<path d="M2 12h3l2-5 3 10 2-5h2"/><circle cx="17.5" cy="14.5" r="3"/><line x1="20" y1="17" x2="22" y2="19"/>', s),
  sliders: (s = 14) => svg('<line x1="4" y1="7" x2="20" y2="7"/><line x1="4" y1="12" x2="20" y2="12"/><line x1="4" y1="17" x2="20" y2="17"/><circle cx="9" cy="7" r="2"/><circle cx="15" cy="12" r="2"/><circle cx="11" cy="17" r="2"/>', s),
  pin: (s = 11) => svg('<path d="M12 17v5"/><path d="M9 10V4h6v6l2 4H7l2-4z"/>', s),
  link: (s = 12) => svg('<path d="M10 13a5 5 0 0 0 7 0l2-2a5 5 0 0 0-7-7l-1 1"/><path d="M14 11a5 5 0 0 0-7 0l-2 2a5 5 0 0 0 7 7l1-1"/>', s),
  folder: (s = 11) => svg('<path d="M3 6a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>', s),
  import: (s = 11) => svg('<path d="M12 3v12"/><polyline points="7 10 12 15 17 10"/><path d="M5 20h14"/>', s),
  edit: (s = 11) => svg('<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/>', s),
  play: (s = 10) => '<svg width="' + s + '" height="' + s + '" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><polygon points="6 4 20 12 6 20 6 4"/></svg>',
  pause: (s = 10) => '<svg width="' + s + '" height="' + s + '" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><rect x="6" y="4" width="4" height="16"/><rect x="14" y="4" width="4" height="16"/></svg>',
  chevronDown: (s = 11) => svg('<polyline points="6 9 12 15 18 9"/>', s),
  chevronUp: (s = 11) => svg('<polyline points="18 15 12 9 6 15"/>', s),
  close: (s = 12) => svg('<line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/>', s),
  check: (s = 12) => svg('<polyline points="20 6 9 17 4 12"/>', s),
  sparkles: (s = 13) => svg('<path d="M12 3l1.8 4.2L18 9l-4.2 1.8L12 15l-1.8-4.2L6 9l4.2-1.8L12 3z"/>', s),
  layers: (s = 13) => svg('<polygon points="12 2 2 7 12 12 22 7 12 2"/><polyline points="2 12 12 17 22 12"/><polyline points="2 17 12 22 22 17"/>', s),
  disc: (s = 13) => svg('<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.5"/>', s),
  code: (s = 13) => svg('<polyline points="8 6 2 12 8 18"/><polyline points="16 6 22 12 16 18"/>', s),
  type: (s = 13) => svg('<polyline points="4 7 4 4 20 4 20 7"/><line x1="12" y1="4" x2="12" y2="20"/><line x1="9" y1="20" x2="15" y2="20"/>', s),
};

export function styleIcon(name: string, size = 12): string {
  switch (name) {
    case "Record":
    case "Magnetic Rose":
      return icons.disc(size);
    case "Codestyle":
    case "Codestyle Visual":
      return icons.code(size);
    case "Constellation":
    case "Web":
    case "Branches":
      return icons.sparkles(size);
    case "Wall":
    case "Notifications":
    case "Native Design Notifications":
      return icons.layers(size);
    default:
      return icons.logo(size);
  }
}
