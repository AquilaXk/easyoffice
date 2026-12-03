// 직접 썼다(PD-392): 시트(SHEET)의 연산을 실제 화면 조작 단계로 바꾸는 표다. 실행은 `copilot-real.js`가 맡는다. 단추는 위치가 아니라 id와 data 속성으로 찾는다
// (메뉴 배치가 바뀌어도 이 표는 그대로다).
//
//   sheet.write(cells)            : 셀을 누르고(click) → 글을 한 자씩 치고(type) → Enter로 확정한다                 기대: 셀의 값·수식이 쓴 글과 같다
//   sheet.format(range, bold)     : 범위를 끌어 선택(drag) → 서식 메뉴를 열고 굵게 항목을 누른다(click)              기대: 범위의 모든 셀이 굵다
//   sheet.structure(insert_rows)  : 행 머리글을 오른쪽 단추로 누르고(contextmenu) → "행 위에 삽입"을 누른다         기대: 아래 셀들이 한 줄 밀렸다
//   sheet.structure(insert_cols)  : 열 머리글 → "열 왼쪽에 삽입"                                                  기대: 오른쪽 셀들이 한 칸 밀렸다
//
// 채우기·글자색·숫자 서식·차트·정렬 같은 나머지 연산, 셀 값이 아닌 글(개행·표지 없는 빈 글), 다른 시트나 보호된 시트는 내부 경로로 적용한다. 셀 하나를 쓰는 단계는 셀을
// 하나씩 센다(`copilot-perform.js`의 `MAX_ANIMATED_CELLS`와 같은 상한 40).

(function (host) {
  "use strict";

  const MAX_CELLS = 40;
  const MAX_FORMAT_CELLS = 24;
  const COORD = /^[A-Z]{1,3}[1-9][0-9]{0,6}$/;
  const SAFE_HEX = /^#?([0-9a-f]{6})$/i;
  const FORMAT_KEYS = new Set(["op", "type", "kind", "sheet", "range", "bold", "italic", "underline", "fill", "color", "numFmt"]);
  const CHART_TYPES = new Set(["column", "bar", "line", "pie", "scatter", "doughnut", "radar", "bubble", "stock", "combo"]);
  const BOLD = /^(600|700|bold)$/;
  const opKind = (op) => String(op?.op || op?.type || op?.kind || "").trim();

  function normalizeHex(raw) {
    const m = SAFE_HEX.exec(String(raw ?? "").trim());
    return m ? `#${m[1].toLowerCase()}` : null;
  }

  function numFmtPlanFor(raw) {
    const fmt = String(raw ?? "").trim();
    if (!fmt || /^general$/i.test(fmt)) return { kind: "preset", btn: "general" };
    if (fmt === "0") return { kind: "preset", btn: "number" };
    if (/^#,##0(?:\.0+)?$/.test(fmt)) return { kind: "dialog", code: fmt };
    if (fmt.includes("%")) return { kind: "preset", btn: "percent" };
    if (fmt.includes("₩") || fmt.includes("$")) return { kind: "preset", btn: "currency" };
    if (/yyyy/i.test(fmt)) return { kind: "preset", btn: "date" };
    return null;
  }

  function createSheetPlanner({ document, getActiveSheetName, getSheetController }) {
    const cellEl = (coord) => () => document.querySelector(`#pane-sheet td[data-cell="${coord}"]`);
    const store = () => getSheetController().snapshotDomSheetCells();
    const sameSheet = (op) => !op.sheet || String(op.sheet) === getActiveSheetName();
    const nameApi = () => host.__EASYOFFICE_SHEET_NAMES__;
    const refs = () => host.__EASYOFFICE_SHEET_REFS__;

    function writeSupport(op) {
      const cells = Array.isArray(op.cells) ? op.cells : [];
      if (cells.length === 0 || cells.length > MAX_CELLS || !sameSheet(op)) return 0;
      const plain = cells.every((cell) => {
        const raw = cell?.raw ?? cell?.formula ?? cell?.value;
        const text = raw === undefined || raw === null ? "" : String(raw);
        const styled = ["bold", "fill", "color", "numFmt", "t"].some((key) => cell[key] !== undefined);
        return COORD.test(String(cell.coord || "").trim().toUpperCase()) && text !== "" && !/[\n\t\r]/.test(text) && !text.startsWith("'") && !styled;
      });
      return plain ? cells.length : 0;
    }

    function formatSupport(op) {
      if (!sameSheet(op) || !Object.keys(op).every((key) => FORMAT_KEYS.has(key))) return 0;
      const range = nameApi()?.parseAddress(String(op.range || "").trim().toUpperCase());
      if (!range || (range.r2 - range.r1 + 1) * (range.c2 - range.c1 + 1) > MAX_FORMAT_CELLS) return 0;
      let actions = 0;
      if (op.bold !== undefined) {
        if (op.bold !== true) return 0;
        actions += 1;
      }
      if (op.italic !== undefined) {
        if (op.italic !== true) return 0;
        actions += 1;
      }
      if (op.underline !== undefined) {
        if (op.underline !== true) return 0;
        actions += 1;
      }
      if (op.fill !== undefined) {
        if (!normalizeHex(op.fill)) return 0;
        actions += 1;
      }
      if (op.color !== undefined) {
        if (!normalizeHex(op.color)) return 0;
        actions += 1;
      }
      if (op.numFmt !== undefined) {
        if (!numFmtPlanFor(op.numFmt)) return 0;
        actions += 1;
      }
      return actions > 0 ? actions : 0;
    }

    function chartSupport(op) {
      if (!sameSheet(op)) return 0;
      const raw = String(op.dataRange ?? op.range ?? "").trim().toUpperCase().replace(/^[^!]+!/, "");
      const range = nameApi()?.parseAddress(raw);
      const chartType = String(op.chartType || op.chartKind || "column").trim().toLowerCase();
      return range && CHART_TYPES.has(chartType) ? 2 : 0;
    }

    function sortSupport(op) {
      if (!sameSheet(op) || String(op.action || "").trim() !== "sort") return 0;
      const range = nameApi()?.parseAddress(String(op.range || "").trim().toUpperCase().replace(/^[^!]+!/, ""));
      return range && range.r2 > range.r1 ? 2 : 0;
    }

    function structureSupport(op) {
      const action = String(op.action || "");
      const at = Number(op.at ?? op.index);
      const count = op.count === undefined ? 1 : Number(op.count);
      return (action === "insert_rows" || action === "insert_cols") && sameSheet(op) && Number.isInteger(at) && at >= 1 && at <= 99 && count === 1 ? 1 : 0;
    }

    /** 화면 조작으로 할 수 있는 모양이면 단계 수, 아니면 0. */
    function supports(op) {
      const kind = opKind(op);
      if (kind === "sheet.write") return writeSupport(op);
      if (kind === "sheet.format") return formatSupport(op);
      if (kind === "sheet.chart") return chartSupport(op);
      if (kind === "sheet.sort_filter") return sortSupport(op);
      return kind === "sheet.structure" ? structureSupport(op) : 0;
    }

    const written = (coord, raw) => () => {
      const entry = store()[coord];
      return raw.startsWith("=") ? entry?.formula === raw : Boolean(entry) && (entry.formula || "") === "" && String(entry.value ?? "") === raw;
    };

    function planWrite(op) {
      const steps = [];
      for (const cell of op.cells) {
        const coord = String(cell.coord).trim().toUpperCase();
        const raw = String(cell.raw ?? cell.formula ?? cell.value);
        const find = cellEl(coord);
        steps.push(
          { act: "click", label: `${coord} 선택`, find, expect: () => document.activeElement === find() },
          { act: "type", label: `${coord} 입력`, text: raw, fast: true },
          { act: "key", key: "Enter", label: `${coord} 확정`, expect: written(coord, raw) },
        );
      }
      // 내부 경로(`executeSheetWrite`)와 같은 자리 표시: 쓴 셀을 모두 감싸는 범위.
      const { parseRef, refOf } = refs();
      const points = op.cells.map((cell) => parseRef(String(cell.coord).trim().toUpperCase()));
      const span = (pick, key) => pick(...points.map((p) => p[key]));
      const range = `${refOf(span(Math.min, "row"), span(Math.min, "col"))}:${refOf(span(Math.max, "row"), span(Math.max, "col"))}`;
      return { steps, locations: [{ module: "SHEET", label: range, sheet: getActiveSheetName(), range }] };
    }

    function selectRangeSteps(range) {
      const { refOf } = refs();
      const first = refOf(range.r1, range.c1);
      const last = refOf(range.r2, range.c2);
      const picked = () => {
        const sel = getSheetController().getSelectionRange?.();
        return Boolean(sel) && sel.r1 === range.r1 && sel.c1 === range.c1 && sel.r2 === range.r2 && sel.c2 === range.c2;
      };
      if (first === last) return { first, last, steps: [{ act: "click", label: `${first} 선택`, find: cellEl(first), expect: picked }] };
      return {
        first,
        last,
        steps: [
          {
            act: "drag",
            label: `${first}:${last} 선택`,
            find: cellEl(first),
            to: () => {
              const r = cellEl(last)()?.getBoundingClientRect();
              return r ? { x: r.left + r.width / 2, y: r.top + r.height / 2 } : { x: 0, y: 0 };
            },
            selectionRect: (x, y) => {
              const a = cellEl(first)()?.getBoundingClientRect();
              if (!a) return null;
              const hit = document.elementFromPoint?.(x, y)?.closest?.("td[data-cell]");
              const b = hit?.getBoundingClientRect() || a;
              const left = Math.min(a.left, b.left);
              const top = Math.min(a.top, b.top);
              const right = Math.max(a.right, b.right);
              const bottom = Math.max(a.bottom, b.bottom);
              return { left, top, right, bottom, width: right - left, height: bottom - top };
            },
            expect: picked,
          },
        ],
      };
    }

    function planFormat(op) {
      const { refOf } = refs();
      const range = nameApi().parseAddress(String(op.range).trim().toUpperCase());
      const coords = [];
      for (let r = range.r1; r <= range.r2; r += 1) for (let c = range.c1; c <= range.c2; c += 1) coords.push(refOf(r, c));
      const snap = store();
      if (op.bold === true && coords.some((coord) => BOLD.test(String(snap[coord]?.style?.fontWeight ?? "")))) return null;
      if (op.italic === true && coords.some((coord) => String(snap[coord]?.style?.fontStyle ?? "") === "italic")) return null;
      if (op.underline === true && coords.some((coord) => String(snap[coord]?.style?.textDecoration ?? "").includes("underline"))) return null;

      const { first, last, steps } = selectRangeSteps(range);
      const formatMenu = () => document.querySelector('[data-menu="format"] > .menu-title');
      const sheetFormatItem = (cmd) => () =>
        Array.from(document.querySelectorAll(`[data-menu="format"] [data-studio-menu-cmd="${cmd}"]`)).find((el) => (el.dataset.kinds || "").split(" ").includes("SHEET"));

      if (op.bold === true) {
        const item = sheetFormatItem("home-bold");
        steps.push(
          { act: "click", label: "서식 메뉴", find: formatMenu, expect: () => (item()?.getBoundingClientRect().height || 0) > 0 },
          { act: "click", label: "굵게", find: item, expect: () => { const now = store(); return coords.every((c) => BOLD.test(String(now[c]?.style?.fontWeight ?? ""))); } },
        );
      }
      if (op.italic === true) {
        const item = sheetFormatItem("home-italic");
        steps.push(
          { act: "click", label: "서식 메뉴", find: formatMenu, expect: () => (item()?.getBoundingClientRect().height || 0) > 0 },
          { act: "click", label: "기울임꼴", find: item, expect: () => { const now = store(); return coords.every((c) => String(now[c]?.style?.fontStyle ?? "") === "italic"); } },
        );
      }
      if (op.underline === true) {
        const item = sheetFormatItem("home-underline");
        steps.push(
          { act: "click", label: "서식 메뉴", find: formatMenu, expect: () => (item()?.getBoundingClientRect().height || 0) > 0 },
          { act: "click", label: "밑줄", find: item, expect: () => { const now = store(); return coords.every((c) => String(now[c]?.style?.textDecoration ?? "").includes("underline")); } },
        );
      }
      const fillHex = op.fill !== undefined ? normalizeHex(op.fill) : null;
      if (fillHex) {
        steps.push(
          { act: "setValue", label: "채우기 색 선택", find: () => document.getElementById("sheet-fill-input"), value: fillHex },
          { act: "click", label: "채우기 색 적용", find: () => document.getElementById("btn-sheet-fill"), expect: () => { const now = store(); return coords.every((c) => Boolean(now[c]?.style?.backgroundColor)); } },
        );
      }
      const colorHex = op.color !== undefined ? normalizeHex(op.color) : null;
      if (colorHex) {
        steps.push(
          { act: "setValue", label: "글꼴 색 선택", find: () => document.getElementById("sheet-font-color-input"), value: colorHex },
          { act: "click", label: "글꼴 색 적용", find: () => document.getElementById("btn-sheet-font-color"), expect: () => { const now = store(); return coords.every((c) => Boolean(now[c]?.style?.color)); } },
        );
      }
      const fmtSpec = op.numFmt !== undefined ? numFmtPlanFor(op.numFmt) : null;
      if (fmtSpec?.kind === "dialog") {
        const dialogItem = () => document.querySelector('[data-menu="format"] [data-sheet-numfmt="dialog"]');
        steps.push(
          { act: "click", label: "서식 메뉴", mark: false, find: formatMenu, expect: () => (dialogItem()?.getBoundingClientRect().height || 0) > 0 },
          { act: "click", label: "셀 서식", mark: false, find: dialogItem, expect: () => document.getElementById("sheet-numfmt-dialog")?.open === true },
          { act: "setValue", label: `표시 형식 (${fmtSpec.code})`, mark: false, find: () => document.getElementById("sheet-numfmt-code"), value: fmtSpec.code },
          {
            act: "click",
            label: "셀 서식 확인",
            mark: false,
            find: () => document.getElementById("btn-sheet-numfmt-apply"),
            expect: () => {
              if (document.getElementById("sheet-numfmt-dialog")?.open !== false) return false;
              const now = store();
              return coords.every((c) => now[c]?.style?.numFmt === fmtSpec.code);
            },
          },
        );
      } else if (fmtSpec?.kind === "preset") {
        const fmtBtn = fmtSpec.btn;
        const toolbarSel = `#icon-toolbar button[data-sheet-numfmt="${fmtBtn}"]`;
        const toolbarEl = document.querySelector(toolbarSel);
        const expectNumFmt = () => {
          const now = store();
          return fmtBtn === "general" ? true : coords.every((c) => Boolean(now[c]?.style?.numFmt));
        };
        if (toolbarEl) {
          steps.push({
            act: "click",
            label: `표시 형식 (${fmtBtn})`,
            find: () => document.querySelector(toolbarSel),
            expect: expectNumFmt,
          });
        } else {
          const subTrigger = () =>
            Array.from(document.querySelectorAll('[data-menu="format"] .md-sub[data-kinds="SHEET"]')).find((el) =>
              Boolean(el.querySelector(`[data-sheet-numfmt="${fmtBtn}"]`)),
            ) || null;
          const menuItem = () => document.querySelector(`[data-menu="format"] [data-sheet-numfmt="${fmtBtn}"]`);
          steps.push(
            { act: "click", label: "서식 메뉴", mark: false, find: formatMenu, expect: () => (subTrigger()?.getBoundingClientRect().height || 0) > 0 },
            { act: "click", label: "표시 형식 메뉴", mark: false, find: subTrigger, expect: () => document.activeElement === subTrigger() },
            { act: "key", label: "표시 형식 열기", mark: false, key: "ArrowRight", expect: () => (menuItem()?.getBoundingClientRect().height || 0) > 0 },
            { act: "click", label: `표시 형식 (${fmtBtn})`, mark: false, find: menuItem, expect: expectNumFmt },
          );
        }
      }
      const label = first === last ? first : `${first}:${last}`;
      return { steps, locations: [{ module: "SHEET", label, sheet: getActiveSheetName(), range: label }] };
    }

    function planChart(op) {
      const raw = String(op.dataRange ?? op.range ?? "").trim().toUpperCase().replace(/^[^!]+!/, "");
      const range = nameApi().parseAddress(raw);
      const chartType = String(op.chartType || op.chartKind || "column").trim().toLowerCase();
      const { first, last, steps } = selectRangeSteps(range);
      const rangeLabel = first === last ? first : `${first}:${last}`;
      const sheetName = getActiveSheetName();
      const beforeCount = host.__EASYOFFICE_SHEET_LAYOUT__?.chartsOf?.(sheetName)?.length || 0;
      const chartMenuItem = () => document.querySelector('[data-menu="insert-object"] [data-studio-menu-cmd="insert-chart"]');
      steps.push(
        { act: "click", label: "삽입 메뉴", mark: false, find: () => document.querySelector('[data-menu="insert-object"] > .menu-title'), expect: () => (chartMenuItem()?.getBoundingClientRect().height || 0) > 0 },
        { act: "click", label: "차트", mark: false, find: chartMenuItem, expect: () => document.getElementById("sheet-chart-dialog")?.open === true },
        { act: "setValue", label: "차트 종류", mark: false, find: () => document.getElementById("sheet-chart-type"), value: chartType },
        { act: "setValue", label: "데이터 범위", mark: false, find: () => document.getElementById("sheet-chart-range"), value: rangeLabel },
      );
      if (op.title) {
        steps.push({ act: "setValue", label: "차트 제목", mark: false, find: () => document.getElementById("sheet-chart-heading"), value: String(op.title) });
      }
      steps.push(
        {
          act: "click",
          label: "차트 확인",
          mark: false,
          find: () => document.getElementById("btn-sheet-chart-ok"),
          expect: () => document.getElementById("sheet-chart-dialog")?.open === false && (host.__EASYOFFICE_SHEET_LAYOUT__?.chartsOf?.(sheetName)?.length || 0) > beforeCount,
        },
        {
          act: "click",
          label: "차트 배치",
          find: () => document.querySelector("#sheet-chart-layer > :last-child"),
        },
      );
      return { steps, locations: [{ module: "SHEET", label: `차트 (${rangeLabel})`, sheet: sheetName, range: rangeLabel }] };
    }

    function planSort(op) {
      const raw = String(op.range || "").trim().toUpperCase().replace(/^[^!]+!/, "");
      const range = nameApi().parseAddress(raw);
      const { first, last, steps } = selectRangeSteps(range);
      const rangeLabel = first === last ? first : `${first}:${last}`;
      const colOffset = Math.max(0, Math.min(range.c2 - range.c1, Number(op.colOffset) || 0));
      const targetCol = range.c1 + colOffset;
      const order = op.ascending === false ? "desc" : "asc";
      const hasHeader = op.hasHeader !== false;
      const sortItem = () => document.querySelector('[data-menu="data"] [data-sheet-act="sort-dialog"]');
      steps.push(
        { act: "click", label: "데이터 메뉴", mark: false, find: () => document.querySelector('[data-menu="data"] > .menu-title'), expect: () => (sortItem()?.getBoundingClientRect().height || 0) > 0 },
        { act: "click", label: "사용자 지정 정렬", mark: false, find: sortItem, expect: () => document.getElementById("sheet-sort-dialog")?.open === true },
        { act: "setValue", label: "머리글 행", mark: false, find: () => document.getElementById("sheet-sort-header"), checked: hasHeader },
        { act: "setValue", label: "정렬 기준 열", mark: false, find: () => document.getElementById("sheet-sort-col-0"), value: String(targetCol) },
        { act: "setValue", label: "정렬 순서", mark: false, find: () => document.getElementById("sheet-sort-order-0"), value: order },
        { act: "click", label: "정렬 확인", mark: false, find: () => document.getElementById("btn-sheet-sort-apply"), expect: () => document.getElementById("sheet-sort-dialog")?.open === false },
      );
      return { steps, locations: [{ module: "SHEET", label: rangeLabel, sheet: getActiveSheetName(), range: rangeLabel }] };
    }

    // 머리글 오른쪽 단추 메뉴로 한 줄(칸)을 넣는다. 기대: 넣은 자리 아래(오른쪽)의 값 있는 셀이 한 칸씩 밀렸다.
    function planInsert(op) {
      const { colName, parseRef, refOf } = refs();
      const isRow = op.action === "insert_rows";
      const at = Number(op.at ?? op.index);
      const header = isRow ? `#pane-sheet th[data-row="${at}"]` : `#pane-sheet th[data-col="${colName(at)}"]`;
      const act = isRow ? "row-insert-above" : "col-insert-left";
      const moved = [];
      for (const [coord, entry] of Object.entries(store())) {
        const p = parseRef(coord);
        if (!p || !(entry.formula || String(entry.value ?? "") !== "") || String(entry.formula || "").startsWith("=")) continue;
        if ((isRow ? p.row : p.col) >= at && moved.length < 40) moved.push({ to: isRow ? refOf(p.row + 1, p.col) : refOf(p.row, p.col + 1), value: String(entry.value ?? "") });
      }
      const label = isRow ? `A${at}` : `${colName(at)}1`;
      return {
        steps: [
          { act: "contextmenu", label: "머리글 메뉴", find: () => document.querySelector(header), expect: () => document.querySelector("#sheet-header-menu")?.hidden === false },
          {
            act: "click",
            label: isRow ? "행 위에 삽입" : "열 왼쪽에 삽입",
            find: () => document.querySelector(`#sheet-header-menu [data-sheet-act="${act}"]`),
            expect: () => {
              const now = store();
              return moved.every((item) => String(now[item.to]?.value ?? "") === item.value);
            },
          },
        ],
        locations: [{ module: "SHEET", label, sheet: getActiveSheetName(), range: label }],
      };
    }

    function plan(op) {
      const kind = opKind(op);
      if (kind === "sheet.write") return planWrite(op);
      if (kind === "sheet.format") return planFormat(op);
      if (kind === "sheet.chart") return planChart(op);
      if (kind === "sheet.sort_filter") return planSort(op);
      return kind === "sheet.structure" ? planInsert(op) : null;
    }

    return { supports, plan };
  }

  host.__EASYOFFICE_COPILOT_REAL_SHEET__ = Object.freeze({ createSheetPlanner });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
