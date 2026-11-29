(function (host) {
  "use strict";

  // 파일 > 인쇄 모양 of the slide editor (PD-408): what a print of the deck puts on a page. 전체 페이지 슬라이드 is the print that was
  // there (one slide a page, `office-print.js`); 메모 페이지 puts a slide with its notes under it; 유인물 puts 1, 2, 3, 4, 6 or 9 slides
  // on a page (the 3 slides of a page stand in one column with lines for notes beside them, the others in a grid read from left to
  // right and down). The pages are built with the slides' own stages (`slidePage` of `office-print.js`), so a slide is printed
  // the way it is shown, and go through the print preview and the print job the slides already use.
  // Reuse (구현 원칙 3단계): (1) a layout library adds nothing to a grid of a few rows and columns; (2) the stage of a slide, the page
  // rules, the preview and the print job are the editor's; (3) the layouts and their cells are written here.
  const PAGE_MM = Object.freeze({ width: 210, height: 297 });
  const MARGIN_MM = 12;
  const GAP_MM = 5;
  const NOTES_SLIDE_MAX_MM = 160;
  const NOTES_SLIDE_SHARE = 0.42;
  const NOTE_LINES = 9;
  const GRIDS = Object.freeze({ 1: [1, 1], 2: [1, 2], 3: [1, 3], 4: [2, 2], 6: [2, 3], 9: [3, 3] });
  const LAYOUTS = Object.freeze([
    { id: "slides", label: "전체 페이지 슬라이드" },
    { id: "notes", label: "메모 페이지" },
    ...Object.keys(GRIDS).map((n) => ({ id: "handout" + n, label: "유인물: 슬라이드 " + n + "개" })),
  ]);
  const IDS = new Set(LAYOUTS.map((l) => l.id));
  let current = "slides";

  const layout = () => current;
  function setLayout(id) {
    if (!IDS.has(id)) return false;
    current = id;
    return true;
  }
  const perPage = (id) => (/^handout(\d)$/.exec(id) ? Number(/^handout(\d)$/.exec(id)[1]) : 0);

  // The slides split into the pages of `per` (at least one slide to a page).
  const chunk = (items, per) => Array.from({ length: Math.ceil(items.length / per) }, (_, i) => items.slice(i * per, (i + 1) * per));

  // The width in mm a slide of `ratio` (width over height) takes in a cell of `cellW` x `cellH` mm.
  const fit = (cellW, cellH, ratio) => Math.max(1, Math.min(cellW, cellH * ratio));

  function sizeBox(el, widthMm) {
    el.style.width = Math.round(widthMm * 100) / 100 + "mm";
  }

  function cellOf(document, stage, widthMm, className) {
    const cell = document.createElement("div");
    cell.className = "eo-print-handout-cell" + (className ? " " + className : "");
    const frame = document.createElement("div");
    frame.className = "eo-print-handout-slide";
    sizeBox(frame, widthMm);
    frame.appendChild(stage);
    cell.appendChild(frame);
    return cell;
  }

  function pageOf(document, pageClass, paperClass, kind) {
    const page = document.createElement("div");
    page.className = pageClass + " " + paperClass + " eo-print-handout eo-print-handout--" + kind;
    return page;
  }

  // Handout pages: `per` slides in a grid (`cols` x `rows`); with 3 slides the grid has a column of lines for notes beside it.
  function handoutPages(ctx, per) {
    const { document, pageClass, paperClass, items, stageOf, ratio } = ctx;
    const [cols, rows] = GRIDS[per];
    const inner = { w: PAGE_MM.width - 2 * MARGIN_MM, h: PAGE_MM.height - 2 * MARGIN_MM };
    const lines = per === 3;
    const slideCols = lines ? 1 : cols;
    const cell = { w: (inner.w * (lines ? 0.5 : 1) - GAP_MM * (slideCols - 1)) / slideCols, h: (inner.h - GAP_MM * (rows - 1)) / rows };
    return chunk(items, per).map((group) => {
      const page = pageOf(document, pageClass, paperClass, "slides");
      const grid = document.createElement("div");
      grid.className = "eo-print-handout-grid";
      grid.style.gridTemplateColumns = `repeat(${lines ? 2 : cols}, 1fr)`;
      grid.style.gridTemplateRows = `repeat(${rows}, 1fr)`;
      grid.style.gap = GAP_MM + "mm";
      grid.style.padding = MARGIN_MM + "mm";
      group.forEach(([slide, index]) => {
        grid.appendChild(cellOf(document, stageOf(slide, index), fit(cell.w, cell.h, ratio)));
        if (lines) {
          const ruled = document.createElement("div");
          ruled.className = "eo-print-handout-lines";
          for (let i = 0; i < NOTE_LINES; i += 1) ruled.appendChild(document.createElement("hr"));
          grid.appendChild(ruled);
        }
      });
      page.appendChild(grid);
      return page;
    });
  }

  // 메모 페이지: the slide on top, its notes under it.
  function notesPages(ctx) {
    const { document, pageClass, paperClass, items, stageOf, ratio } = ctx;
    const inner = { w: PAGE_MM.width - 2 * MARGIN_MM, h: PAGE_MM.height - 2 * MARGIN_MM };
    return items.map(([slide, index]) => {
      const page = pageOf(document, pageClass, paperClass, "notes");
      const grid = document.createElement("div");
      grid.className = "eo-print-handout-grid eo-print-handout-grid--notes";
      grid.style.padding = MARGIN_MM + "mm";
      grid.appendChild(cellOf(document, stageOf(slide, index), Math.min(NOTES_SLIDE_MAX_MM, fit(inner.w, inner.h * NOTES_SLIDE_SHARE, ratio))));
      const notes = document.createElement("div");
      notes.className = "eo-print-handout-notes";
      notes.textContent = String(slide.notes ?? "").trim();
      grid.appendChild(notes);
      page.appendChild(grid);
      return page;
    });
  }

  // The pages of the current layout for `items` (`[slide, index]` pairs of the slides to print); `stageOf(slide, index)` draws a slide.
  function buildPages(ctx) {
    const per = perPage(current);
    return per > 0 ? handoutPages(ctx, per) : notesPages(ctx);
  }

  // The menu items of 파일 > 인쇄 모양 (`print-layout:<id>`); the print preview shows the change.
  function createSlideHandout(deps) {
    const { document } = deps;
    const say = (msg) => {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    function run(act) {
      const m = /^print-layout:(\w+)$/.exec(act);
      if (!m) return false;
      if (setLayout(m[1])) {
        say("인쇄 모양: " + LAYOUTS.find((l) => l.id === m[1]).label);
        void host.__EASYOFFICE_PRINT_PREVIEW__?.refreshNow?.();
      }
      return true;
    }
    return { bind() {}, run, closeAll() {} };
  }

  host.__EASYOFFICE_SLIDE_HANDOUT__ = { LAYOUTS, GRIDS, layout, setLayout, buildPages, chunk, fit, PAGE_MM };
  host.__EASYOFFICE_CREATE_SLIDE_HANDOUT__ = createSlideHandout;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
