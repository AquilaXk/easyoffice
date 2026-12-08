(function (host) {
  "use strict";

  // The one icon set of the shell (PD-088). Every icon is a 24x24 stroke drawing built from plain
  // path data (no characters, no emoji, no external files) and inserted as an SVG element, so it
  // follows `currentColor` in both themes. Controls declare `data-icon="name"`; their accessible
  // name always comes from `aria-label` or visible text, never from the drawing.

  const SVG_NS = "http://www.w3.org/2000/svg";
  const circle = (cx, cy, r) =>
    "M" + (cx - r) + " " + cy + "a" + r + " " + r + " 0 1 0 " + 2 * r + " 0a" + r + " " + r + " 0 1 0 " + -2 * r + " 0";

  const ICONS = Object.freeze({
    save: ["M5 4h11l3 3v13H5z", "M8 4v5h7V4", "M8 20v-6h8v6"],
    undo: ["M9 14L4 9l5-5", "M4 9h10a6 6 0 0 1 0 12h-3"],
    redo: ["M15 14l5-5-5-5", "M20 9H10a6 6 0 0 0 0 12h3"],
    cut: ["M6 3l9 11", "M18 3l-9 11", circle(6, 18, 2.5), circle(18, 18, 2.5)],
    copy: ["M9 9h10v11H9z", "M5 15V4h10"],
    paste: ["M8 5H5v15h14v-3", "M8 3h6v4H8z", "M12 11h8v9h-8z"],
    table: ["M4 5h16v14H4z", "M4 10h16", "M4 15h16", "M10 5v14"],
    link: ["M10 14a4 4 0 0 0 5.7 0l3.3-3.3a4 4 0 0 0-5.7-5.7L12 6.3", "M14 10a4 4 0 0 0-5.7 0L5 13.3a4 4 0 0 0 5.7 5.7l1.3-1.3"],
    header: ["M4 4h16v16H4z", "M4 9h16"],
    footnote: ["M5 5h14v10H5z", "M8 19h8", "M9 9h6"],
    find: ["M3 20l5-5", circle(14, 10, 5.5), "M11 10h6"],
    search: [circle(10.5, 10.5, 6.5), "M15.5 15.5L21 21"],
    "chevron-down": ["M5.5 9L12 15.5L18.5 9"],
    "chevron-up": ["M5.5 15L12 8.5L18.5 15"],
    "chevron-right": ["M9 5.5L15.5 12L9 18.5"],
    "arrow-right": ["M4.5 12H19.5", "M13 6L19.5 12L13 18"],
    // Clean-room 24x24 stroke icons for the format painter (PD-395) and copilot panel (PD-388, PD-475).
    paintbrush: [
      "M18.5 3.5L20.5 5.5L13.5 12.5L11.5 10.5Z",
      "M11.5 10.5L13.5 12.5L11.5 14.5C9.5 16.5 7 18.5 4 19.5C5 16.5 7 14 9.5 12.5Z",
      "M9.5 12.5L11.5 14.5",
    ],
    "thumbs-up": [
      "M3.5 10.5H7.5V20.5H3.5Z",
      "M7.5 10.5L11 3.5C12.5 3.5 13.5 4.8 13.5 6.5V9.5H18.5C19.8 9.5 20.7 10.7 20.4 12L18.9 18.8C18.6 19.8 17.7 20.5 16.6 20.5H7.5",
    ],
    "thumbs-down": [
      "M16.5 3.5H20.5V13.5H16.5Z",
      "M16.5 13.5L13 20.5C11.5 20.5 10.5 19.2 10.5 17.5V14.5H5.5C4.2 14.5 3.3 13.3 3.6 12L5.1 5.2C5.4 4.2 6.3 3.5 7.4 3.5H16.5",
    ],
    "rotate-ccw": ["M4 11a8 8 0 1 1 2.3 5.7", "M4 5v6h6"],
    "arrow-up": ["M12 19.5V4.5", "M6 11L12 4.5L18 11"],
    "arrow-down": ["M12 4.5V19.5", "M6 13L12 19.5L18 13"],
    ellipsis: [circle(5.5, 12, 1.25), circle(12, 12, 1.25), circle(18.5, 12, 1.25)],
    settings: [
      circle(12, 12, 3),
      circle(12, 12, 6.5),
      "M12 2.5V5.5",
      "M12 18.5V21.5",
      "M2.5 12H5.5",
      "M18.5 12H21.5",
      "M5.3 5.3L7.4 7.4",
      "M16.6 16.6L18.7 18.7",
      "M18.7 5.3L16.6 7.4",
      "M7.4 16.6L5.3 18.7",
    ],
    "message-square": ["M4 4.5H20V16.5H8.5L4 20.5Z"],
    "text-cursor": ["M12 4.5V19.5", "M8.5 4.5H15.5", "M8.5 19.5H15.5", "M9.5 12H14.5"],
    "circle-alert": [circle(12, 12, 9.5), "M12 7.5V13", "M12 16.5H12.01"],
    "circle-help": [
      circle(12, 12, 9.5),
      "M9.25 9.25C9.25 7.6 10.5 6.5 12 6.5C13.6 6.5 14.75 7.6 14.75 9C14.75 10.5 12.75 11 12 12.5V13.25",
      "M12 16.75H12.01",
    ],
    "pen-tool": [
      "M12 3.5L18.5 14L15 17.5H9L5.5 14Z",
      "M9 17.5H15V20.5H9Z",
      "M12 3.5V11",
      circle(12, 12.5, 1.5),
    ],
    loader: [
      "M12 3V6.5",
      "M12 17.5V21",
      "M3 12H6.5",
      "M17.5 12H21",
      "M5.6 5.6L8.1 8.1",
      "M15.9 15.9L18.4 18.4",
      "M18.4 5.6L15.9 8.1",
      "M8.1 15.9L5.6 18.4",
    ],
    stop: ["M7 7h10v10H7z"],
    bold: ["M7 4h6a4 4 0 0 1 0 8H7z", "M7 12h7a4 4 0 0 1 0 8H7z"],
    italic: ["M10 4h8", "M6 20h8", "M15 4L9 20"],
    underline: ["M7 4v7a5 5 0 0 0 10 0V4", "M5 20h14"],
    strikethrough: ["M4 12h16", "M16 6.5C15 5 13.5 4.5 12 4.5c-2.5 0-4 1.2-4 3 0 4.5 8 2.5 8 7 0 1.8-1.7 3-4 3-2 0-3.7-.8-4.5-2.2"],
    superscript: ["M4 9l7 10", "M11 9L4 19", "M15 6a2 2 0 1 1 3.4 1.4L15 11h4"],
    subscript: ["M4 6l7 10", "M11 6L4 16", "M15 15a2 2 0 1 1 3.4 1.4L15 20h4"],
    "text-color": ["M6 16L12 4l6 12", "M8 12h8", "M5 20h14"],
    highlighter: ["M14 4l6 6-8 8H6v-6z", "M4 21h10"],
    "valign-top": ["M4 4h16", "M12 20V8", "M8 12l4-4 4 4"],
    "valign-middle": ["M4 12h16", "M12 3v6", "M9 6l3 3 3-3", "M12 21v-6", "M9 18l3-3 3 3"],
    "valign-bottom": ["M4 20h16", "M12 4v12", "M8 12l4 4 4-4"],
    "border-all": ["M4 4h16v16H4z", "M4 12h16", "M12 4v16"],
    "align-left": ["M4 6h16", "M4 10h10", "M4 14h16", "M4 18h10"],
    "align-center": ["M4 6h16", "M7 10h10", "M4 14h16", "M7 18h10"],
    "align-right": ["M4 6h16", "M10 10h10", "M4 14h16", "M10 18h10"],
    "align-justify": ["M4 6h16", "M4 10h16", "M4 14h16", "M4 18h16"],
    "align-distribute": ["M4 6h16", "M4 10h16", "M4 14h16", "M4 18h12", "M18 18h2"],
    "align-divide": ["M4 6h16", "M4 10h16", "M4 14h8", "M14 14h6", "M4 18h16"],
    "line-spacing": ["M9 6h11", "M9 12h11", "M9 18h11", "M4 8V4l-1.5 1.5", "M4 16v4l-1.5-1.5"],
    "zoom-in": [circle(10.5, 10.5, 6.5), "M15.5 15.5L21 21", "M10.5 8v5", "M8 10.5h5"],
    "zoom-out": [circle(10.5, 10.5, 6.5), "M15.5 15.5L21 21", "M8 10.5h5"],
    "fit-width": ["M4 12h16", "M8 8l-4 4 4 4", "M16 8l4 4-4 4"],
    "fit-page": ["M5 4h14v16H5z", "M9 9h6v6H9z"],
    percent: ["M19 5L5 19", circle(7.5, 7.5, 2.5), circle(16.5, 16.5, 2.5)],
    plus: ["M12 4.5V19.5", "M4.5 12H19.5"],
    minus: ["M4.5 12H19.5"],
    close: ["M6 6l12 12", "M18 6L6 18"],
    sun: [circle(12, 12, 4), "M12 3v2", "M12 19v2", "M3 12h2", "M19 12h2", "M5.6 5.600l1.4 1.4", "M17 17l1.4 1.4", "M5.6 18.400L7 17", "M17 7l1.4-1.4"],
    moon: ["M20 14.500A8 8 0 1 1 9.5 4 6.5 6.5 0 0 0 20 14.500z"],
    file: ["M6 3h8l5 5v13H6z", "M14 3v5h5"],
    "file-doc": ["M6 3h8l5 5v13H6z", "M14 3v5h5", "M9 12h7", "M9 15h7", "M9 18h4"],
    "file-hwp": ["M6 3h8l5 5v13H6z", "M14 3v5h5", "M10 11h5", "M12.500 11v1.500", circle(12.500, 16, 2.200)],
    "file-sheet": ["M6 3h8l5 5v13H6z", "M14 3v5h5", "M9 12h7", "M9 16h7", "M12.500 12v8"],
    "file-slide": ["M6 3h8l5 5v13H6z", "M14 3v5h5", "M9 12h7v5H9z"],
    "file-base": ["M6 3h8l5 5v13H6z", "M14 3v5h5", "M9 12h7v6H9z", "M9 15h7", "M11.500 12v6"],
    "file-board": ["M6 3h8l5 5v13H6z", "M14 3v5h5", "M9 11.500h3v2.500H9z", "M13 15.500h3v2.500h-3z", "M12 12.750h2.500v2.750"],
    "file-pdf": ["M6 3h8l5 5v13H6z", "M14 3v5h5", "M9 17c1.500-1.500 2.500-3.500 2.500-5.500 0 2 1 4 3.500 5.500-2-.2-4-.2-6 0z"],
    "file-convert": ["M6 3h8l5 5v13H6z", "M14 3v5h5", "M9 13h6", "M13 11l2 2-2 2", "M15 18H9", "M11 16l-2 2 2 2"],
    "file-plus": ["M6 3h8l5 5v13H6z", "M14 3v5h5", "M12 12v6", "M9 15h6"],
    "folder-open": ["M3 7h6l2 2h10v10H3z", "M3 19l3-8h17l-3 8"],
    activity: ["M3 12h4l3-8 4 16 3-8h4"],
    ribbon: ["M4 5h16v5H4z", "M4 14h5v5H4z", "M12 14h8v5h-8z"],
    sidebar: ["M4 4h16v16H4z", "M9 4v16"],
    command: ["M9 9V6.500A2.5 2.5 0 1 0 6.5 9H9zm0 0h6m-6 0v6m6-6V6.500A2.5 2.5 0 1 1 17.5 9H15zm0 0v6m0 0h2.500a2.5 2.5 0 1 1-2.5 2.500V15zm0 0H9m0 0H6.500A2.5 2.5 0 1 0 9 17.500V15z"],
    shield: ["M12 3l8 3v6c0 4.5-3.2 8-8 9-4.8-1-8-4.5-8-9V6z"],
    check: ["M5 12l5 5 9-10"],
    "slicer-multi": ["M3.5 6.5l1.8 1.8 3.2-3.2", "M11.5 6.5h8.5", "M3.5 12.5l1.8 1.8 3.2-3.2", "M11.5 12.5h8.5", "M3.5 18.5l1.8 1.8 3.2-3.2", "M11.5 18.5h8.5"],
    "filter-clear": ["M3 5h16l-6 7v6l-4-2v-4z", "M16 15l5 5", "M21 15l-5 5"],
    "indent-increase": ["M4 5h16", "M12 10h8", "M12 14h8", "M4 19h16", "M4 8l4 4-4 4"],
    "indent-decrease": ["M4 5h16", "M12 10h8", "M12 14h8", "M4 19h16", "M8 8l-4 4 4 4"],
    "chevron-left": ["M15 5.5L8.5 12L15 18.5"],
    "switch-vertical": ["M7 4v16", "M4 7l3-3 3 3", "M17 20V4", "M14 17l3 3 3-3"],
    trash: ["M4 7h16", "M9 7V4h6v3", "M6 7l1 13h10l1-13", "M10 11v6", "M14 11v6"],
    "columns-3": ["M4 5h16v14H4z", "M9.33 5v14", "M14.67 5v14"],
    "rotate-cw": ["M20 11a8 8 0 1 0-2.3 5.7", "M20 5v6h-6"],
    "pin-down": ["M6 6h12l-6 11z"],
    "pin-up": ["M6 18h12l-6-11z"],
    cursor: ["M5 4l6 15 2.4-5.2L19 11z", "M13.4 13.8l4.6 4.6"],
    "text-box": ["M4 5h16v14H4z", "M8 9h8", "M12 9v6"],
    "chart-bar": ["M4 20h16", "M7 17v-5", "M12 17V7", "M17 17v-9"],
    "connect-ortho": ["M4 6h4v4H4z", "M16 14h4v4h-4z", "M8 8h4v8h4"],
    "connect-curved": ["M4 6h4v4H4z", "M16 14h4v4h-4z", "M8 8c5 0 3 8 8 8"],
    "layers-front": ["M8 4h12v12H8z", "M4 12h4v8h8v-4"],
    "layers-back": ["M4 8h11v11H4z", "M9 8V4h11v11h-5"],
    printer: ["M7 8V4h10v4", "M5 17H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-1", "M7 14h10v6H7z"],
    "file-export-pdf": ["M6 3h8l5 5v13H6z", "M14 3v5h5", "M12 11v6", "M9.5 14.5L12 17l2.5-2.5"],
    autosum: ["M18 6H7l5.5 6L7 18h11"],
    // Clean-room visibility toggle icons for the slide selection pane (PD-445, PD-475).
    eye: [
      "M2.5 12C4.8 7.8 8.1 6 12 6C15.9 6 19.2 7.8 21.5 12C19.2 16.2 15.9 18 12 18C8.1 18 4.8 16.2 2.5 12Z",
      circle(12, 12, 3),
    ],
    "eye-off": [
      "M9.8 6.3C10.5 6.1 11.2 6 12 6C15.9 6 19.2 7.8 21.5 12C20.5 13.8 19.2 15.2 17.7 16.2",
      "M14.2 17.7C13.5 17.9 12.8 18 12 18C8.1 18 4.8 16.2 2.5 12C3.5 10.2 4.8 8.8 6.3 7.8",
      "M9.88 9.88A3 3 0 0 0 14.12 14.12",
      "M3.5 3.5L20.5 20.5",
    ],
  });

  function createIcon(document, name) {
    const paths = ICONS[name];
    if (!paths) throw new Error("알 수 없는 아이콘입니다: " + name);
    const make = typeof document.createElementNS === "function"
      ? (tag) => document.createElementNS(SVG_NS, tag)
      : (tag) => document.createElement(tag);
    const svg = make("svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("width", "16");
    svg.setAttribute("height", "16");
    svg.setAttribute("fill", "none");
    svg.setAttribute("stroke", "currentColor");
    svg.setAttribute("stroke-width", "1.75");
    svg.setAttribute("stroke-linecap", "round");
    svg.setAttribute("stroke-linejoin", "round");
    svg.setAttribute("aria-hidden", "true");
    svg.setAttribute("focusable", "false");
    svg.setAttribute("class", "eo-icon");
    for (const d of paths) {
      const path = make("path");
      path.setAttribute("d", d);
      svg.appendChild(path);
    }
    return svg;
  }

  // Replaces whatever the element showed (a glyph fallback) with the named drawing.
  function setIcon(document, el, name) {
    if (!el) return;
    el.dataset.icon = name;
    while (el.firstChild) el.firstChild.remove();
    el.appendChild(createIcon(document, name));
  }

  function applyIcons(document, root) {
    const scope = root || document;
    for (const el of scope.querySelectorAll("[data-icon]")) {
      if (el.querySelector("svg")) continue;
      setIcon(document, el, el.dataset.icon);
    }
  }

  // The theme toggle shows the theme it would switch to, announced through its accessible name.
  function syncThemeToggle(document, theme) {
    const btn = document.getElementById("btn-theme-toggle");
    if (!btn) return;
    const dark = theme === "dark";
    const label = dark ? "라이트 모드로 전환" : "다크 모드로 전환";
    btn.setAttribute("aria-label", label);
    btn.title = label;
    setIcon(document, btn, dark ? "sun" : "moon");
  }

  host.__EASYOFFICE_ICONS__ = { ICONS, createIcon, setIcon, applyIcons, syncThemeToggle };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
