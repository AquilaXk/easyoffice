// Custom SpreadsheetML table style builder dialog (ECMA-376 §18.8.40-41, §18.18.77 ST_TableStyleType).
// Renders interactive controls for the 13 table style regions, bounded stripe counts (1..9),
// theme swatches, border edge toggles, and a live 5x5 cell preview powered by `sheet-table-style.js`.

(function (host) {
  "use strict";

  const REGION_ITEMS = [
    ["w", "전체 표"],
    ["h", "머리글 행"],
    ["t", "요약 행"],
    ["r1", "첫째 행 줄무늬"],
    ["r2", "둘째 행 줄무늬"],
    ["c1", "첫째 열 줄무늬"],
    ["c2", "둘째 열 줄무늬"],
    ["fc", "첫째 열"],
    ["lc", "마지막 열"],
    ["fh", "첫째 머리글 셀"],
    ["lh", "마지막 머리글 셀"],
    ["ft", "첫째 요약 셀"],
    ["lt", "마지막 요약 셀"],
  ];
  const STRIPE_REGIONS = new Set(["r1", "r2", "c1", "c2"]);
  const BORDER_EDGES = [
    ["t", "위쪽"],
    ["b", "아래쪽"],
    ["l", "왼쪽"],
    ["r", "오른쪽"],
    ["h", "가로 안쪽"],
    ["v", "세로 안쪽"],
  ];
  const THEME_LABELS = [
    "배경 1", "텍스트 1", "배경 2", "텍스트 2",
    "강조 1", "강조 2", "강조 3", "강조 4", "강조 5", "강조 6",
  ];
  const MAX_CUSTOM_STYLES = 1000;
  const DEFAULT_NAME_PREFIX = "표 스타일 ";

  function nextCustomStyleName(styleApi, customMap) {
    const used = new Set(Object.keys(customMap || {}).map((k) => k.toLowerCase()));
    let n = 1;
    while (used.has((DEFAULT_NAME_PREFIX + n).toLowerCase()) || styleApi.isBuiltIn(DEFAULT_NAME_PREFIX + n)) {
      n += 1;
    }
    return DEFAULT_NAME_PREFIX + n;
  }

  function cleanHex6(raw) {
    const s = String(raw || "").trim().replace(/^#/, "").toLowerCase();
    return /^[0-9a-f]{6}$/.test(s) ? s : "";
  }

  function serializeElement(raw, key) {
    if (!raw || typeof raw !== "object") return null;
    const out = {};
    if (raw.f) out.f = raw.f;
    if (raw.c) out.c = raw.c;
    if (raw.b) out.b = 1;
    if (raw.i) out.i = 1;
    if (STRIPE_REGIONS.has(key)) {
      const sz = Number(raw.sz);
      if (sz >= 2 && sz <= 9) out.sz = Math.trunc(sz);
    }
    const edges = {};
    for (const [edgeKey] of BORDER_EDGES) {
      if (raw.bd?.[edgeKey]) edges[edgeKey] = raw.bd[edgeKey];
    }
    if (Object.keys(edges).length > 0) out.bd = edges;
    return Object.keys(out).length > 0 ? out : null;
  }

  function serializeStyleDef(draft) {
    const def = {};
    for (const [key] of REGION_ITEMS) {
      const cleaned = serializeElement(draft[key], key);
      if (cleaned) def[key] = cleaned;
    }
    return def;
  }

  function emptyRegionState() {
    return { f: "", c: "", b: false, i: false, sz: 1, bd: {} };
  }

  function createSheetTableStyleUi({ document, kit, getCustomStyles, onSave }) {
    const styleApi = host.__EASYOFFICE_SHEET_TABLE_STYLE__;
    const picker = host.__EASYOFFICE_COLOR_PICKER__;
    const { $, openDialog, closeDialog, note, setSelect, fireChange } = kit;
    let draft = {};
    let activeRegion = "h";
    let borderColor = "000000";
    let eventsBound = false;

    function activeDraft() {
      if (!draft[activeRegion]) draft[activeRegion] = emptyRegionState();
      return draft[activeRegion];
    }

    function setChipPreview(hostId, hex, emptyBg) {
      const chip = $(hostId)?.querySelector(".dialog-swatch-chip");
      if (chip) chip.style.background = hex ? "#" + hex : emptyBg;
    }

    function populateThemeSwatches(containerId, currentHex, onPick) {
      const container = $(containerId);
      if (!container) return;
      container.replaceChildren();
      styleApi.themeColors().slice(0, 10).forEach((hex, idx) => {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "sb-hl-swatch" + (currentHex === hex ? " selected" : "");
        btn.style.background = "#" + hex;
        btn.title = `${THEME_LABELS[idx]} (#${hex})`;
        btn.setAttribute("aria-label", THEME_LABELS[idx]);
        btn.dataset.themeSlot = String(idx);
        btn.addEventListener("click", () => onPick(hex));
        container.appendChild(btn);
      });
    }

    function refreshPreviewGrid() {
      const container = $("sheet-ts-preview");
      if (!container) return;
      container.replaceChildren();
      const def = serializeStyleDef(draft);
      const flags = {
        header: true,
        totals: true,
        firstColumn: true,
        lastColumn: true,
        rowStripes: true,
        columnStripes: true,
      };
      const grid = styleApi.previewCells("__preview__", flags, Object.keys(def).length > 0 ? def : { w: {} });
      for (const row of grid || []) {
        for (const look of row) {
          const cell = document.createElement("span");
          cell.className = "sheet-table-sample-cell";
          if (look.fill) cell.style.backgroundColor = "#" + look.fill;
          const shadows = styleApi.shadowsOf(look);
          if (shadows.length > 0) cell.style.boxShadow = shadows.join(", ");
          const textBar = document.createElement("span");
          textBar.className = "sheet-table-sample-bar" + (look.bold ? " bold" : "");
          const fg = look.color && !(look.color === "000000" && !look.fill)
            ? "#" + look.color
            : look.fill
              ? "#" + styleApi.autoTextColor(look.fill)
              : "var(--color-text)";
          textBar.style.backgroundColor = fg;
          cell.appendChild(textBar);
          container.appendChild(cell);
        }
      }
    }

    function refreshControls() {
      const cur = draft[activeRegion] || emptyRegionState();
      const boldBox = $("sheet-ts-bold");
      const italicBox = $("sheet-ts-italic");
      if (boldBox) boldBox.checked = Boolean(cur.b);
      if (italicBox) italicBox.checked = Boolean(cur.i);

      const stripeRow = $("sheet-ts-stripe-row");
      if (stripeRow) stripeRow.hidden = !STRIPE_REGIONS.has(activeRegion);
      const stripeInput = $("sheet-ts-stripe-size");
      if (stripeInput) stripeInput.value = String(Math.max(1, Math.min(9, Number(cur.sz) || 1)));

      setChipPreview("sheet-ts-fill-host", cur.f || "", "transparent");
      setChipPreview("sheet-ts-font-host", cur.c || "", "var(--color-text)");
      setChipPreview("sheet-ts-border-host", borderColor, "var(--color-text)");

      populateThemeSwatches("sheet-ts-fill-theme", cur.f || "", (hex) => {
        activeDraft().f = hex;
        refreshControls();
      });
      populateThemeSwatches("sheet-ts-font-theme", cur.c || "", (hex) => {
        activeDraft().c = hex;
        refreshControls();
      });

      const firstEdge = BORDER_EDGES.map(([k]) => cur.bd?.[k]).find(Boolean);
      if (firstEdge) {
        const sep = firstEdge.indexOf(":");
        const line = sep === -1 ? firstEdge : firstEdge.slice(0, sep);
        const col = sep === -1 ? "" : firstEdge.slice(sep + 1);
        if ($("sheet-ts-border-line")) setSelect("sheet-ts-border-line", line || "thin");
        if (col) {
          borderColor = col;
          setChipPreview("sheet-ts-border-host", borderColor, "var(--color-text)");
        }
      }
      for (const [edgeKey] of BORDER_EDGES) {
        const btn = document.querySelector(`#sheet-table-style-dialog [data-ts-edge="${edgeKey}"]`);
        if (btn) btn.setAttribute("aria-pressed", cur.bd?.[edgeKey] ? "true" : "false");
      }
      refreshPreviewGrid();
    }

    function toggleEdge(edgeKey) {
      const cur = activeDraft();
      cur.bd = cur.bd || {};
      if (cur.bd[edgeKey]) {
        delete cur.bd[edgeKey];
      } else {
        const line = $("sheet-ts-border-line")?.value || "thin";
        cur.bd[edgeKey] = line + ":" + (borderColor || "000000");
      }
      refreshControls();
    }

    function applyLineStyleToEdges() {
      const cur = draft[activeRegion];
      if (!cur?.bd) return;
      const line = $("sheet-ts-border-line")?.value || "thin";
      let updated = false;
      for (const [edgeKey] of BORDER_EDGES) {
        if (cur.bd[edgeKey]) {
          cur.bd[edgeKey] = line + ":" + (borderColor || "000000");
          updated = true;
        }
      }
      if (updated) refreshPreviewGrid();
    }

    function open(seedDef = null) {
      bindOnce();
      const existing = getCustomStyles();
      const theme = styleApi.themeColors();
      draft = seedDef ? structuredClone(seedDef) : {
        h: { f: theme[4], c: theme[0], b: true, i: false, sz: 1, bd: { b: "medium:" + theme[4] } },
        r1: { f: styleApi.applyTint(theme[4], 0.8), c: "", b: false, i: false, sz: 1, bd: {} },
        t: { f: "", c: "", b: true, i: false, sz: 1, bd: { t: "double:" + theme[4] } },
      };
      for (const key of Object.keys(draft)) {
        draft[key].b = Boolean(draft[key].b);
        draft[key].i = Boolean(draft[key].i);
        draft[key].bd = { ...(draft[key].bd || {}) };
      }
      activeRegion = "h";
      borderColor = theme[4] || "000000";
      const nameInput = $("sheet-ts-name");
      if (nameInput) nameInput.value = nextCustomStyleName(styleApi, existing);
      setSelect("sheet-ts-element", activeRegion);
      setSelect("sheet-ts-border-line", "thin");
      note("sheet-ts-status", "");
      refreshControls();
      openDialog("sheet-table-style-dialog");
      nameInput?.focus?.();
      nameInput?.select?.();
      return true;
    }

    function submit() {
      const name = String($("sheet-ts-name")?.value || "").trim();
      if (!name) {
        note("sheet-ts-status", "스타일 이름을 입력");
        return;
      }
      if (Array.from(name).length > 255) {
        note("sheet-ts-status", "이름은 255자까지");
        return;
      }
      if (styleApi.isBuiltIn(name)) {
        note("sheet-ts-status", "기본 제공 스타일 이름은 쓸 수 없음");
        return;
      }
      const existing = getCustomStyles();
      if (!existing[name] && Object.keys(existing).length >= MAX_CUSTOM_STYLES) {
        note("sheet-ts-status", "사용자 지정 스타일은 1,000개까지");
        return;
      }
      const def = serializeStyleDef(draft);
      closeDialog("sheet-table-style-dialog");
      onSave(name, def);
    }

    function bindOnce() {
      if (eventsBound) return;
      eventsBound = true;
      const selectEl = $("sheet-ts-element");
      if (selectEl && kit.optionsOf(selectEl).length === 0) {
        for (const [val, label] of REGION_ITEMS) {
          const opt = document.createElement("option");
          opt.value = val;
          opt.textContent = label;
          selectEl.appendChild(opt);
        }
        fireChange(selectEl);
      }
      selectEl?.addEventListener("change", () => {
        activeRegion = selectEl.value || "h";
        refreshControls();
      });
      $("sheet-ts-bold")?.addEventListener("change", (ev) => {
        activeDraft().b = Boolean(ev.target.checked);
        refreshPreviewGrid();
      });
      $("sheet-ts-italic")?.addEventListener("change", (ev) => {
        activeDraft().i = Boolean(ev.target.checked);
        refreshPreviewGrid();
      });
      $("sheet-ts-stripe-size")?.addEventListener("input", (ev) => {
        activeDraft().sz = Math.max(1, Math.min(9, Math.trunc(Number(ev.target.value) || 1)));
        refreshPreviewGrid();
      });
      $("sheet-ts-border-line")?.addEventListener("change", applyLineStyleToEdges);
      $("btn-sheet-ts-clear-elem")?.addEventListener("click", () => {
        delete draft[activeRegion];
        refreshControls();
      });
      $("sheet-table-style-dialog")?.addEventListener("click", (ev) => {
        const edgeBtn = ev.target?.closest?.("[data-ts-edge]");
        if (edgeBtn) toggleEdge(edgeBtn.dataset.tsEdge);
      });
      if (picker) {
        const fillHost = $("sheet-ts-fill-host");
        if (fillHost) {
          picker.setupColorPicker(fillHost, (picked) => {
            activeDraft().f = picked ? cleanHex6(picked) : "";
            refreshControls();
          }, { clear: true, clearLabel: "색 없음" });
        }
        const fontHost = $("sheet-ts-font-host");
        if (fontHost) {
          picker.setupColorPicker(fontHost, (picked) => {
            activeDraft().c = picked ? cleanHex6(picked) : "";
            refreshControls();
          }, { clear: true, clearLabel: "자동" });
        }
        const borderHost = $("sheet-ts-border-host");
        if (borderHost) {
          picker.setupColorPicker(borderHost, (picked) => {
            borderColor = picked ? cleanHex6(picked) || "000000" : "000000";
            setChipPreview("sheet-ts-border-host", borderColor, "var(--color-text)");
            applyLineStyleToEdges();
          }, { clear: true, clearLabel: "자동" });
        }
      }
      $("btn-sheet-ts-ok")?.addEventListener("click", submit);
      $("sheet-ts-name")?.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter") {
          ev.preventDefault();
          submit();
        }
      });
    }

    return { open, ensureBound: bindOnce };
  }

  host.__EASYOFFICE_CREATE_SHEET_TABLE_STYLE_UI__ = createSheetTableStyleUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
