(function (host) {
  "use strict";

  // 파일 > 인쇄 모양 of the slide editor (PD-408): what a print of the deck puts on a page. 전체 페이지 슬라이드 is the print that was
  // there (one slide a page, `office-print.js`); 메모 페이지 puts a slide with its notes under it; 개요 prints the slide titles
  // and indented bullet outline across A4 pages; 유인물 puts 1, 2, 3, 4, 6 or 9 slides on a page (the 3 slides of a page stand in
  // one column with lines for notes beside them, the others in a grid read from left to right and down). 메모·유인물·개요 pages
  // share the optional handout header/footer (날짜·머리글·바닥글·페이지 번호) configured in `#slide-footer-dialog`.
  // Reuse (구현 원칙 3단계): (1) a layout library adds nothing to a grid of a few rows and columns; (2) the stage of a slide, the page
  // rules, the preview and the print job are the editor's; (3) the layouts, outline pagination and header/footer chrome are written here.
  const PAGE_MM = Object.freeze({ width: 210, height: 297 });
  const MARGIN_MM = 12;
  const CHROME_MM = 8;
  const GAP_MM = 5;
  const NOTES_SLIDE_MAX_MM = 160;
  const NOTES_SLIDE_SHARE = 0.42;
  const NOTE_LINES = 9;
  const OUTLINE_CHARS_PER_LINE = 56;
  const OUTLINE_MAX_UNITS = 34;
  const MAX_HF_TEXT = 256;
  const GRIDS = Object.freeze({ 1: [1, 1], 2: [1, 2], 3: [1, 3], 4: [2, 2], 6: [2, 3], 9: [3, 3] });
  const LAYOUTS = Object.freeze([
    { id: "slides", label: "전체 페이지 슬라이드" },
    { id: "notes", label: "메모 페이지" },
    { id: "outline", label: "개요" },
    ...Object.keys(GRIDS).map((n) => ({ id: "handout" + n, label: "유인물: 슬라이드 " + n + "개" })),
  ]);
  const IDS = new Set(LAYOUTS.map((l) => l.id));
  const DEFAULT_HF = Object.freeze({ date: null, header: "", footer: "", pageNumber: false });
  let current = "slides";
  let handoutHf = { ...DEFAULT_HF };

  const layout = () => current;
  function setLayout(id) {
    if (!IDS.has(id)) return false;
    current = id;
    return true;
  }

  function normalizeHandoutHf(raw) {
    const shared = host.__EASYOFFICE_SLIDE_EXT__?.normalizeHandoutFooter;
    if (typeof shared === "function") return { ...DEFAULT_HF, ...(shared(raw) || {}) };
    if (!raw || typeof raw !== "object") return { ...DEFAULT_HF };
    const d = raw.date && typeof raw.date === "object" ? raw.date : null;
    const text = d?.kind === "fixed" ? String(d.text ?? "").trim().slice(0, 128) : "";
    return {
      date: d ? (text ? { kind: "fixed", text } : { kind: "auto" }) : null,
      header: String(raw.header ?? "").trim().slice(0, MAX_HF_TEXT),
      footer: String(raw.footer ?? "").trim().slice(0, MAX_HF_TEXT),
      pageNumber: Boolean(raw.pageNumber),
    };
  }

  const handoutHeaderFooter = () => ({ ...handoutHf, date: handoutHf.date ? { ...handoutHf.date } : null });
  function setHandoutHeaderFooter(next) {
    handoutHf = normalizeHandoutHf(next);
    return handoutHeaderFooter();
  }

  function resolveHfDate(hf, now) {
    if (!hf?.date) return "";
    if (hf.date.kind === "fixed") return hf.date.text;
    const fmt = host.__EASYOFFICE_SLIDE_EXT__?.todayText;
    if (typeof fmt === "function") return fmt(now);
    const d = now instanceof Date ? now : new Date();
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }

  function hasTopBar(hf) {
    return Boolean(hf && (hf.header || hf.date));
  }

  function hasBottomBar(hf) {
    return Boolean(hf && (hf.footer || hf.pageNumber));
  }

  function appendChrome(document, page, bodyEl, hf, pageIndex, now) {
    const top = hasTopBar(hf);
    const bottom = hasBottomBar(hf);
    if (top) {
      const bar = document.createElement("div");
      bar.className = "eo-print-handout-bar eo-print-handout-bar--top";
      const hSpan = document.createElement("span");
      hSpan.className = "eo-print-handout-header";
      hSpan.textContent = hf.header || "";
      const dSpan = document.createElement("span");
      dSpan.className = "eo-print-handout-date";
      dSpan.textContent = resolveHfDate(hf, now);
      bar.appendChild(hSpan);
      bar.appendChild(dSpan);
      page.appendChild(bar);
    }
    page.appendChild(bodyEl);
    if (bottom) {
      const bar = document.createElement("div");
      bar.className = "eo-print-handout-bar eo-print-handout-bar--bottom";
      const fSpan = document.createElement("span");
      fSpan.className = "eo-print-handout-footer";
      fSpan.textContent = hf.footer || "";
      const pSpan = document.createElement("span");
      pSpan.className = "eo-print-handout-page";
      pSpan.textContent = hf.pageNumber ? String(pageIndex + 1) : "";
      bar.appendChild(fSpan);
      bar.appendChild(pSpan);
      page.appendChild(bar);
    }
  }

  function slideOutlineLines(slide) {
    const rawTitle = String(slide?.title ?? "").trim();
    const rawBody = slide?.lower !== undefined && slide?.lower !== null ? slide.lower : (slide?.body ?? "");
    const bodyLines = String(rawBody).split(/\r?\n/);
    const levels = Array.isArray(slide?.bulletLevels) ? slide.bulletLevels : [];
    const bullets = [];
    for (let i = 0; i < bodyLines.length; i += 1) {
      const text = bodyLines[i].trim();
      if (!text) continue;
      const lvl = Math.max(0, Math.min(4, Number(levels[i]) || 0));
      bullets.push({ text, level: lvl });
    }
    let title = rawTitle;
    if (Array.isArray(slide?.elements)) {
      for (const el of slide.elements) {
        if (!el || (el.kind !== "textbox" && el.kind !== "shape")) continue;
        const lines = String(el.text ?? "").split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
        if (lines.length === 0) continue;
        if (!title) {
          title = lines[0];
          for (let i = 1; i < lines.length; i += 1) bullets.push({ text: lines[i], level: 0 });
        } else {
          for (const line of lines) {
            if (line !== title) bullets.push({ text: line, level: 0 });
          }
        }
      }
    }
    return { title, bullets };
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

  function resolveContextHf(ctx) {
    return ctx.handoutFooter !== undefined ? normalizeHandoutHf(ctx.handoutFooter) : handoutHf;
  }

  // Handout pages: `per` slides in a grid (`cols` x `rows`); with 3 slides the grid has a column of lines for notes beside it.
  function handoutPages(ctx, per) {
    const { document, pageClass, paperClass, items, stageOf, ratio } = ctx;
    const hf = resolveContextHf(ctx);
    const chromeH = (hasTopBar(hf) ? CHROME_MM : 0) + (hasBottomBar(hf) ? CHROME_MM : 0);
    const [cols, rows] = GRIDS[per];
    const inner = { w: PAGE_MM.width - 2 * MARGIN_MM, h: PAGE_MM.height - 2 * MARGIN_MM - chromeH };
    const lines = per === 3;
    const slideCols = lines ? 1 : cols;
    const cell = { w: (inner.w * (lines ? 0.5 : 1) - GAP_MM * (slideCols - 1)) / slideCols, h: (inner.h - GAP_MM * (rows - 1)) / rows };
    return chunk(items, per).map((group, pageIndex) => {
      const page = pageOf(document, pageClass, paperClass, "slides");
      const grid = document.createElement("div");
      grid.className = "eo-print-handout-grid";
      grid.style.gridTemplateColumns = `repeat(${lines ? 2 : cols}, 1fr)`;
      grid.style.gridTemplateRows = `repeat(${rows}, 1fr)`;
      grid.style.gap = GAP_MM + "mm";
      group.forEach(([slide, index]) => {
        grid.appendChild(cellOf(document, stageOf(slide, index), fit(cell.w, cell.h, ratio)));
        if (lines) {
          const ruled = document.createElement("div");
          ruled.className = "eo-print-handout-lines";
          for (let i = 0; i < NOTE_LINES; i += 1) ruled.appendChild(document.createElement("hr"));
          grid.appendChild(ruled);
        }
      });
      appendChrome(document, page, grid, hf, pageIndex, ctx.now);
      return page;
    });
  }

  // 메모 페이지: the slide on top, its notes under it.
  function notesPages(ctx) {
    const { document, pageClass, paperClass, items, stageOf, ratio } = ctx;
    const hf = resolveContextHf(ctx);
    const chromeH = (hasTopBar(hf) ? CHROME_MM : 0) + (hasBottomBar(hf) ? CHROME_MM : 0);
    const inner = { w: PAGE_MM.width - 2 * MARGIN_MM, h: PAGE_MM.height - 2 * MARGIN_MM - chromeH };
    return items.map(([slide, index], pageIndex) => {
      const page = pageOf(document, pageClass, paperClass, "notes");
      const grid = document.createElement("div");
      grid.className = "eo-print-handout-grid eo-print-handout-grid--notes";
      grid.appendChild(cellOf(document, stageOf(slide, index), Math.min(NOTES_SLIDE_MAX_MM, fit(inner.w, inner.h * NOTES_SLIDE_SHARE, ratio))));
      const notes = document.createElement("div");
      notes.className = "eo-print-handout-notes";
      notes.textContent = String(slide.notes ?? "").trim();
      grid.appendChild(notes);
      appendChrome(document, page, grid, hf, pageIndex, ctx.now);
      return page;
    });
  }

  // 개요 인쇄: numbered slide titles and indented bullet lines, paginated onto A4 sheets
  // (splitting long slides at bullet boundaries so no lines are clipped).
  function outlinePages(ctx) {
    const { document, pageClass, paperClass, items } = ctx;
    const hf = resolveContextHf(ctx);
    const maxUnits = OUTLINE_MAX_UNITS - (hasTopBar(hf) ? 2 : 0) - (hasBottomBar(hf) ? 2 : 0);
    const bulletUnits = (b) => Math.max(1, Math.ceil(Array.from(b.text).length / OUTLINE_CHARS_PER_LINE));
    const groups = [];
    let currentGroup = [];
    let used = 0;
    const flushPage = () => {
      if (currentGroup.length > 0) {
        groups.push(currentGroup);
        currentGroup = [];
        used = 0;
      }
    };
    for (const [slide, index] of items) {
      const { title, bullets } = slideOutlineLines(slide);
      const firstNeed = 2 + (bullets.length > 0 ? bulletUnits(bullets[0]) : 0);
      if (currentGroup.length > 0 && used + firstNeed > maxUnits) flushPage();
      let chunk = { index, title, continued: false, bullets: [] };
      used += 2;
      for (const b of bullets) {
        const bu = bulletUnits(b);
        if (chunk.bullets.length > 0 && used + bu > maxUnits) {
          currentGroup.push(chunk);
          flushPage();
          chunk = { index, title, continued: true, bullets: [b] };
          used = 2 + bu;
        } else {
          chunk.bullets.push(b);
          used += bu;
        }
      }
      currentGroup.push(chunk);
    }
    flushPage();
    return groups.map((group, pageIndex) => {
      const page = pageOf(document, pageClass, paperClass, "outline");
      const body = document.createElement("div");
      body.className = "eo-print-outline-body";
      for (const entry of group) {
        const section = document.createElement("section");
        section.className = "eo-print-outline-slide";
        const heading = document.createElement("h2");
        heading.className = "eo-print-outline-title";
        const num = document.createElement("span");
        num.className = "eo-print-outline-num";
        num.textContent = String(entry.index + 1);
        const text = document.createElement("span");
        const baseTitle = entry.title || `슬라이드 ${entry.index + 1}`;
        text.textContent = entry.continued ? `${baseTitle} (계속)` : baseTitle;
        heading.appendChild(num);
        heading.appendChild(text);
        section.appendChild(heading);
        if (entry.bullets.length > 0) {
          const list = document.createElement("ul");
          list.className = "eo-print-outline-list";
          for (const b of entry.bullets) {
            const li = document.createElement("li");
            li.className = "eo-print-outline-item";
            li.dataset.level = String(b.level);
            li.textContent = b.text;
            list.appendChild(li);
          }
          section.appendChild(list);
        }
        body.appendChild(section);
      }
      appendChrome(document, page, body, hf, pageIndex, ctx.now);
      return page;
    });
  }

  // The pages of the current layout for `items` (`[slide, index]` pairs of the slides to print); `stageOf(slide, index)` draws a slide.
  function buildPages(ctx) {
    if (current === "outline") return outlinePages(ctx);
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

  host.__EASYOFFICE_SLIDE_HANDOUT__ = {
    LAYOUTS, GRIDS, layout, setLayout, handoutHeaderFooter, setHandoutHeaderFooter,
    slideOutlineLines, buildPages, chunk, fit, PAGE_MM,
  };
  host.__EASYOFFICE_CREATE_SLIDE_HANDOUT__ = createSlideHandout;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
