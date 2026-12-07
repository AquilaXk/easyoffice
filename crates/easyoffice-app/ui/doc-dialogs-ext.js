(function (host) {
  "use strict";

  const MAIL_MERGE_TOKEN_RE = /\{\{([^}]+)\}\}/g;
  const MAIL_MERGE_TOKEN_TEST_RE = /\{\{([^}]+)\}\}/;
  const DEFAULT_MERGE_FIELDS = ["성명", "기관명", "일자"];
  const SHAPE_KINDS = new Set(["roundRect", "rect", "callout", "ellipse", "triangle", "diamond", "rightArrow"]);
  const CHART_LEGENDS = new Set(["right", "bottom", "top", "left", "none"]);
  const SVG_NS = "http://www.w3.org/2000/svg";

  function collectMergeTokens(docEditor) {
    const seen = new Set();
    const tokens = [];
    const text = String(docEditor?.textContent || "");
    for (const m of text.matchAll(MAIL_MERGE_TOKEN_RE)) {
      const key = m[1].trim();
      if (key && !seen.has(key)) {
        seen.add(key);
        tokens.push(key);
      }
    }
    return tokens;
  }

  function replaceTokensInText(text, valueMap) {
    const mmData = host.__EASYOFFICE_DOC_MAILMERGE_DATA__;
    const afterRules = mmData?.evalMailRules ? mmData.evalMailRules(text, valueMap) : String(text || "");
    return afterRules.replace(MAIL_MERGE_TOKEN_RE, (full, rawKey) => {
      const key = String(rawKey || "").trim();
      return Object.hasOwn(valueMap, key) ? valueMap[key] : full;
    });
  }

  const EXCLUDED_MERGE_CONTAINERS = "#hwp-manuscript-preview, footer, .eo-doc-notes, [data-eo-comments], [data-eo-hf]";

  function isExcludedMergeNode(node) {
    if (!node || node.nodeType !== 1) return false;
    const tag = String(node.tagName || "").toUpperCase();
    if (tag === "FOOTER" || node.id === "hwp-manuscript-preview") return true;
    if (node.classList?.contains?.("eo-doc-notes")) return true;
    const ds = node.dataset;
    return Boolean(ds && (ds.eoComments !== undefined || ds.eoHf !== undefined));
  }

  function mergeTokensInDom(docEditor, valueMap) {
    let replaced = 0;
    const walk = (node) => {
      if (!node || isExcludedMergeNode(node)) return;
      if (node.nodeType === 3) {
        const val = node.nodeValue || "";
        if (!val.includes("{{")) return;
        const nextVal = replaceTokensInText(val, valueMap);
        if (nextVal !== val) {
          node.nodeValue = nextVal;
          replaced += 1;
        }
        return;
      }
      if (node.nodeType === 1 && (!node.childNodes || node.childNodes.length === 0)) {
        const raw = node.textContent || "";
        if (MAIL_MERGE_TOKEN_TEST_RE.test(raw) && !node.closest?.(EXCLUDED_MERGE_CONTAINERS)) {
          const next = replaceTokensInText(raw, valueMap);
          if (next !== raw) {
            node.textContent = next;
            replaced += 1;
          }
        }
        return;
      }
      Array.from(node.childNodes || []).forEach(walk);
    };
    walk(docEditor);
    return replaced;
  }

  function createDocDialogsExt(deps) {
    const {
      document,
      getDocRuns,
      getDocTable,
      insertTextAtSelection,
      withDocStyleUndo,
      computeSmartStats,
      renderModuleOutline,
      getActiveModule,
      openToolDialog,
      closeDialog,
      setFeedback,
    } = deps;

    const $ = (id) => document.getElementById(id);
    let pendingMailMergeRun = null;
    let mergeRecords = [];
    let mergeRecordIdx = 0;
    let mergePreviewOn = false;
    let mergeLoadSeq = 0;
    let editingShapeFig = null;
    let editingChartFig = null;
    let editingChartOriginalType = "";
    let bound = false;

    function addMergeFieldRow(name, val) {
      const list = $("doc-mailmerge-rows");
      if (!list) return;
      const row = document.createElement("div");
      row.className = "dialog-row doc-mailmerge-row";
      const keyInput = document.createElement("input");
      keyInput.type = "text";
      keyInput.className = "dialog-input doc-mm-key";
      keyInput.value = name;
      keyInput.setAttribute("aria-label", "필드 이름");
      const valInput = document.createElement("input");
      valInput.type = "text";
      valInput.className = "dialog-text-input doc-mm-val";
      valInput.value = val;
      valInput.setAttribute("aria-label", "필드 값");
      row.appendChild(keyInput);
      row.appendChild(valInput);
      list.appendChild(row);
      return { keyInput, valInput };
    }

    function syncMergeRecordUi() {
      const nav = $("doc-mailmerge-nav");
      const indicator = $("doc-mailmerge-rec-label");
      const batchBtn = $("btn-doc-mailmerge-all");
      const hasData = mergeRecords.length > 0;
      if (nav) nav.hidden = !hasData;
      if (batchBtn) batchBtn.hidden = mergeRecords.length < 2;
      if (indicator && hasData) indicator.textContent = (mergeRecordIdx + 1) + " / " + mergeRecords.length;
      if (hasData) {
        const rec = mergeRecords[mergeRecordIdx] || {};
        const list = $("doc-mailmerge-rows");
        if (list) {
          list.replaceChildren();
          const editorTokens = collectMergeTokens($("doc-editor"));
          const keys = [...new Set([...editorTokens, ...Object.keys(rec)])];
          for (const k of keys) addMergeFieldRow(k, rec[k] ?? "");
        }
      }
      syncMergePreview();
    }

    function syncMergePreview() {
      const box = $("doc-mailmerge-preview");
      const btn = $("btn-doc-mailmerge-preview");
      if (btn) btn.setAttribute("aria-pressed", mergePreviewOn ? "true" : "false");
      if (!box) return;
      if (!mergePreviewOn) {
        box.hidden = true;
        box.textContent = "";
        return;
      }
      const map = readMergeMapFromDialog();
      const mmData = host.__EASYOFFICE_DOC_MAILMERGE_DATA__;
      const editorText = String($("doc-editor")?.textContent || "");
      box.hidden = false;
      box.textContent = mmData?.formatRecordPreview ? mmData.formatRecordPreview(editorText, map, replaceTokensInText) : replaceTokensInText(editorText, map);
    }

    function clearMergeRecords() {
      mergeRecords = [];
      mergeRecordIdx = 0;
      const list = $("doc-mailmerge-rows");
      if (list) {
        list.replaceChildren();
        const tokens = collectMergeTokens($("doc-editor"));
        const keys = tokens.length > 0 ? tokens : DEFAULT_MERGE_FIELDS;
        for (const key of keys) addMergeFieldRow(key, "");
      }
      syncMergeRecordUi();
    }

    function loadMergeDataText(rawText, fileName) {
      mergeLoadSeq += 1;
      const mmData = host.__EASYOFFICE_DOC_MAILMERGE_DATA__;
      const res = mmData?.parseDataSourceText?.(rawText, fileName);
      const st = $("doc-mailmerge-status");
      if (!res || res.error) {
        if (st) st.textContent = res?.error || "데이터 원본을 읽지 못했습니다.";
        return false;
      }
      mergeWorkbookSheets = null;
      syncMergeSheetUi([], "");
      mergeRecords = res.records;
      mergeRecordIdx = 0;
      syncMergeRecordUi();
      if (st) st.textContent = "레코드 " + mergeRecords.length + "건 불러옴";
      return true;
    }

    let mergeWorkbookSheets = null;

    function syncMergeSheetUi(sheetNames, activeSheet) {
      const row = $("doc-mailmerge-sheet-row");
      const sel = $("doc-mailmerge-sheet");
      if (!row || !sel) return;
      if (!Array.isArray(sheetNames) || sheetNames.length === 0) {
        row.hidden = true;
        sel.replaceChildren();
        return;
      }
      sel.replaceChildren();
      for (const name of sheetNames) {
        const opt = document.createElement("option");
        opt.value = name;
        opt.textContent = name;
        sel.appendChild(opt);
      }
      sel.value = activeSheet || sheetNames[0];
      row.hidden = false;
    }

    function loadMergeWorkbookSheets(sheets, sheetName, outerSeq) {
      if (Number.isInteger(outerSeq)) {
        if (outerSeq !== mergeLoadSeq) return false;
      } else {
        mergeLoadSeq += 1;
      }
      const mmData = host.__EASYOFFICE_DOC_MAILMERGE_DATA__;
      const res = mmData?.parseWorkbookSheets?.(sheets, sheetName);
      const st = $("doc-mailmerge-status");
      if (res?.sheetNames?.length > 0) {
        mergeWorkbookSheets = sheets;
        syncMergeSheetUi(res.sheetNames, res.activeSheet);
      }
      if (!res || res.error) {
        clearMergeRecords();
        if (st) st.textContent = res?.error || "시트 데이터를 읽지 못했습니다.";
        return false;
      }
      mergeRecords = res.records;
      mergeRecordIdx = 0;
      syncMergeRecordUi();
      if (st) st.textContent = "레코드 " + mergeRecords.length + "건 불러옴 (" + res.activeSheet + ")";
      return true;
    }

    async function loadMergeXlsxBytes(bytes, fileName, outerSeq) {
      const seq = Number.isInteger(outerSeq) ? outerSeq : (mergeLoadSeq += 1);
      const st = $("doc-mailmerge-status");
      const mmData = host.__EASYOFFICE_DOC_MAILMERGE_DATA__;
      const decoded = await mmData?.decodeXlsxForMailMerge?.(
        bytes,
        fileName,
        host.__EASYOFFICE_INVOKE_BACKEND__,
        host.__EASYOFFICE_SHEET_UTILS__?.bytesToBase64,
        host.btoa,
      );
      if (seq !== mergeLoadSeq) return false;
      if (!decoded || decoded.error) {
        if (st) st.textContent = decoded?.error || "통합 문서를 읽지 못했습니다.";
        return false;
      }
      return loadMergeWorkbookSheets(decoded.sheets, "", seq);
    }

    function openMailMergeDialog(onSubmit) {
      bind();
      mergeLoadSeq += 1;
      pendingMailMergeRun = onSubmit;
      mergePreviewOn = false;
      const editor = $("doc-editor");
      const list = $("doc-mailmerge-rows");
      if (!list) return;
      list.replaceChildren();
      const tokens = collectMergeTokens(editor);
      if (mergeRecords.length > 0) {
        syncMergeRecordUi();
      } else {
        const keys = tokens.length > 0 ? tokens : DEFAULT_MERGE_FIELDS;
        for (const key of keys) addMergeFieldRow(key, "");
        syncMergeRecordUi();
      }
      const st = $("doc-mailmerge-status");
      if (st) st.textContent = mergeRecords.length > 0 ? "레코드 " + mergeRecords.length + "건 연결됨" : tokens.length > 0 ? "문서 필드 " + tokens.length + "개" : "";
      openToolDialog("doc-mailmerge-dialog");
      list.querySelector(".doc-mm-val")?.focus?.();
    }

    function readMergeMapFromDialog() {
      const list = $("doc-mailmerge-rows");
      const map = Object.create(null);
      if (!list) return map;
      for (const row of list.querySelectorAll(".doc-mailmerge-row")) {
        const key = String(row.querySelector(".doc-mm-key")?.value || "").trim();
        const val = String(row.querySelector(".doc-mm-val")?.value ?? "");
        if (key && val !== "") map[key] = val;
      }
      return map;
    }

    function applyMailMergeDialog() {
      const values = readMergeMapFromDialog();
      const st = $("doc-mailmerge-status");
      if (Object.keys(values).length === 0) {
        if (st) st.textContent = "치환할 필드 값이 없습니다.";
        return;
      }
      const run = pendingMailMergeRun;
      mergeLoadSeq += 1;
      pendingMailMergeRun = null;
      closeDialog?.("doc-mailmerge-dialog");
      run?.(values);
    }

    function applyMailMergeAllRecords() {
      const editor = $("doc-editor");
      const st = $("doc-mailmerge-status");
      if (!editor || mergeRecords.length === 0) {
        if (st) st.textContent = "연결된 데이터 원본이 없습니다.";
        return;
      }
      const mmData = host.__EASYOFFICE_DOC_MAILMERGE_DATA__;
      const cap = mmData?.MAX_BATCH_MERGE_RECORDS || 100;
      const docText = String(editor.textContent || "");
      const slice = mergeRecords
        .filter((rec) => !(mmData?.shouldSkipRecord?.(docText, rec)))
        .slice(0, cap);
      if (slice.length === 0) {
        if (st) st.textContent = "조건에 맞는 병합 레코드가 없습니다.";
        return;
      }
      const preserved = [];
      const templateNodes = [];
      for (const child of Array.from(editor.children || [])) {
        if (isExcludedMergeNode(child)) preserved.push(child);
        else templateNodes.push(child);
      }
      if (templateNodes.length === 0) return;
      mergeLoadSeq += 1;
      pendingMailMergeRun = null;
      closeDialog?.("doc-mailmerge-dialog");
      withDocStyleUndo(() => {
        const out = [];
        slice.forEach((rec, idx) => {
          const clones = templateNodes.map((n) => n.cloneNode(true));
          if (idx > 0 && clones[0]?.dataset) clones[0].dataset.eoBreak = "page";
          clones.forEach((c) => mergeTokensInDom(c, rec));
          out.push(...clones);
        });
        editor.replaceChildren(...out, ...preserved);
        computeSmartStats();
        renderModuleOutline(getActiveModule());
      });
      setFeedback?.("전체 레코드 병합 완료 (" + slice.length + "건)");
    }

    function insertMergeTokenField() {
      const firstKey = String($("doc-mailmerge-rows")?.querySelector(".doc-mm-key")?.value || "").trim() || "필드";
      const token = "{{" + firstKey + "}}";
      mergeLoadSeq += 1;
      closeDialog?.("doc-mailmerge-dialog");
      withDocStyleUndo(() => {
        if (!insertTextAtSelection(token)) {
          const editor = $("doc-editor");
          const p = document.createElement("p");
          p.textContent = token;
          if (editor) insertBlockAfterCaret(editor, p);
        }
        computeSmartStats();
      });
      setFeedback?.("병합 필드 삽입: " + token);
    }

    function buildShapeSvg(kind, wMm, hMm, fillHex, strokeHex, strokeW) {
      const svg = document.createElementNS(SVG_NS, "svg");
      svg.setAttribute("viewBox", "0 0 240 100");
      svg.setAttribute("aria-hidden", "true");
      svg.classList.add("eo-doc-shape-svg");
      svg.style.width = Math.max(24, Math.min(180, wMm)) + "mm";
      svg.style.height = Math.max(12, Math.min(120, hMm)) + "mm";
      let shapeEl;
      if (kind === "ellipse") {
        shapeEl = document.createElementNS(SVG_NS, "ellipse");
        shapeEl.setAttribute("cx", "120");
        shapeEl.setAttribute("cy", "50");
        shapeEl.setAttribute("rx", "114");
        shapeEl.setAttribute("ry", "44");
      } else if (kind === "callout") {
        shapeEl = document.createElementNS(SVG_NS, "path");
        shapeEl.setAttribute("d", "M 8 6 H 232 V 76 H 96 L 68 96 V 76 H 8 Z");
      } else if (kind === "triangle") {
        shapeEl = document.createElementNS(SVG_NS, "polygon");
        shapeEl.setAttribute("points", "120,6 234,94 6,94");
      } else if (kind === "diamond") {
        shapeEl = document.createElementNS(SVG_NS, "polygon");
        shapeEl.setAttribute("points", "120,6 234,50 120,94 6,50");
      } else if (kind === "rightArrow") {
        shapeEl = document.createElementNS(SVG_NS, "polygon");
        shapeEl.setAttribute("points", "6,28 152,28 152,6 234,50 152,94 152,72 6,72");
      } else {
        shapeEl = document.createElementNS(SVG_NS, "rect");
        shapeEl.setAttribute("x", "6");
        shapeEl.setAttribute("y", "6");
        shapeEl.setAttribute("width", "228");
        shapeEl.setAttribute("height", "88");
        if (kind === "roundRect") shapeEl.setAttribute("rx", "14");
      }
      shapeEl.setAttribute("fill", fillHex);
      shapeEl.setAttribute("stroke", strokeHex);
      shapeEl.setAttribute("stroke-width", String(Math.max(0, Math.min(12, Number(strokeW) || 2))));
      svg.appendChild(shapeEl);
      return svg;
    }

    function insertBlockAfterCaret(editor, node) {
      const range = getDocRuns?.()?.currentRange?.();
      let block = range?.startContainer || null;
      while (block && block.parentNode !== editor) block = block.parentNode;
      if (block && block.parentNode === editor) {
        editor.insertBefore(node, block.nextSibling);
        return;
      }
      const tail = Array.from(editor.children || []).find((el) => {
        const tag = String(el.tagName || "").toUpperCase();
        const ds = el.dataset;
        return tag === "FOOTER" || el.id === "hwp-manuscript-preview" || Boolean(ds && (ds.eoHf !== undefined || ds.eoNotes !== undefined || ds.eoComments !== undefined));
      });
      if (tail) editor.insertBefore(node, tail);
      else editor.appendChild(node);
    }

    function syncShapeSwatch(id) {
      const input = $(id);
      const chip = input?.parentElement?.querySelector?.(".dialog-swatch-chip");
      chip?.style?.setProperty?.("--dialog-swatch", input?.value || "");
    }

    function renderDocShapeInto(fig, spec) {
      fig.className = "eo-doc-shape";
      fig.dataset.eoShape = spec.kind;
      fig.dataset.eoShapeFill = spec.fillHex;
      fig.dataset.eoShapeStroke = spec.strokeHex;
      fig.dataset.eoShapeStrokeW = String(spec.strokeW);
      fig.dataset.eoShapeTextColor = spec.textColor;
      fig.dataset.eoShapeW = String(spec.wMm);
      fig.dataset.eoShapeH = String(spec.hMm);
      const cleanAlt = host.__EASYOFFICE_A11Y_CORE__?.cleanAltText || host.__EASYOFFICE_SAVE_PAYLOAD_TABLE__?.cleanAltText;
      const alt = cleanAlt ? cleanAlt(spec.alt) : String(spec.alt || "").replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim().slice(0, 1024);
      if (alt) {
        fig.dataset.eoAlt = alt;
        fig.setAttribute("aria-label", alt);
      } else {
        delete fig.dataset.eoAlt;
        fig.removeAttribute("aria-label");
      }
      const svg = buildShapeSvg(spec.kind, spec.wMm, spec.hMm, spec.fillHex, spec.strokeHex, spec.strokeW);
      const cap = document.createElement("p");
      cap.className = "eo-doc-shape-text";
      cap.setAttribute("contenteditable", "true");
      cap.style.color = spec.textColor;
      cap.textContent = spec.text;
      fig.replaceChildren(svg, cap);
    }

    const isDocEditBlocked = () => Boolean(host.__EASYOFFICE_DOC_REVIEW_PANE__?.guardEditing?.(document, $("doc-editor")));

    function openShapeDialog(existingFig) {
      bind();
      if (isDocEditBlocked()) return;
      editingShapeFig = existingFig?.classList?.contains?.("eo-doc-shape") ? existingFig : null;
      const ds = editingShapeFig?.dataset || {};
      if ($("doc-shape-type")) $("doc-shape-type").value = SHAPE_KINDS.has(ds.eoShape) ? ds.eoShape : "roundRect";
      if ($("doc-shape-text")) $("doc-shape-text").value = editingShapeFig ? (editingShapeFig.querySelector(".eo-doc-shape-text")?.textContent || "") : "도형";
      if ($("doc-shape-fill")) $("doc-shape-fill").value = ds.eoShapeFill || "#dbeafe";
      if ($("doc-shape-stroke")) $("doc-shape-stroke").value = ds.eoShapeStroke || "#2563eb";
      if ($("doc-shape-stroke-w")) $("doc-shape-stroke-w").value = ds.eoShapeStrokeW || "2";
      if ($("doc-shape-text-color")) $("doc-shape-text-color").value = ds.eoShapeTextColor || "#1f2937";
      if ($("doc-shape-w")) $("doc-shape-w").value = ds.eoShapeW || "64";
      if ($("doc-shape-h")) $("doc-shape-h").value = ds.eoShapeH || "28";
      if ($("doc-shape-alt")) $("doc-shape-alt").value = ds.eoAlt || "";
      const delBtn = $("btn-doc-shape-delete");
      if (delBtn) delBtn.hidden = !editingShapeFig;
      syncShapeSwatch("doc-shape-fill");
      syncShapeSwatch("doc-shape-stroke");
      const st = $("doc-shape-status");
      if (st) st.textContent = "";
      openToolDialog("doc-shape-dialog");
      $("doc-shape-text")?.focus?.();
    }

    function applyShapeDialog() {
      const editor = $("doc-editor");
      if (!editor || isDocEditBlocked()) {
        editingShapeFig = null;
        closeDialog?.("doc-shape-dialog");
        return;
      }
      const kindRaw = $("doc-shape-type")?.value || "roundRect";
      const spec = {
        kind: SHAPE_KINDS.has(kindRaw) ? kindRaw : "roundRect",
        text: String($("doc-shape-text")?.value || "").trim() || "도형",
        fillHex: $("doc-shape-fill")?.value || "#dbeafe",
        strokeHex: $("doc-shape-stroke")?.value || "#2563eb",
        strokeW: Number($("doc-shape-stroke-w")?.value) || 2,
        textColor: $("doc-shape-text-color")?.value || "#1f2937",
        wMm: Number($("doc-shape-w")?.value) || 64,
        hMm: Number($("doc-shape-h")?.value) || 28,
        alt: String($("doc-shape-alt")?.value || "").trim().slice(0, 1024),
      };
      const target = editingShapeFig;
      editingShapeFig = null;
      closeDialog?.("doc-shape-dialog");
      withDocStyleUndo(() => {
        if (target && target.parentNode) {
          renderDocShapeInto(target, spec);
        } else {
          const fig = document.createElement("figure");
          renderDocShapeInto(fig, spec);
          insertBlockAfterCaret(editor, fig);
        }
        computeSmartStats();
        renderModuleOutline(getActiveModule());
      });
      setFeedback?.(target ? "도형 서식 수정 완료" : "도형 삽입 완료");
    }

    function readChartJson(ds) {
      if (!ds?.eoChartJson) return null;
      try {
        const parsed = JSON.parse(ds.eoChartJson);
        if (!Array.isArray(parsed?.categories) || !Array.isArray(parsed?.series)) return null;
        const categories = parsed.categories.map((c) => String(c ?? "").trim()).filter(Boolean).slice(0, 256);
        const series = parsed.series.slice(0, 32).map((s, idx) => ({
          name: String(s?.name ?? "").trim() || ("계열 " + (idx + 1)),
          values: Array.isArray(s?.values) ? s.values.slice(0, 256).map((v) => (Number.isFinite(Number(v)) ? Number(v) : 0)) : [],
        })).filter((s) => s.values.length > 0);
        return categories.length > 0 && series.length > 0 ? { categories, series } : null;
      } catch {
        return null;
      }
    }

    function formatChartCategories(categories) {
      return categories.map((c) => (/[,"]/.test(c) ? "\"" + c.replace(/"/g, "\"\"") + "\"" : c)).join(", ");
    }

    function parseChartCategories(raw) {
      const s = String(raw || "");
      const out = [];
      let cur = "";
      let inQuotes = false;
      for (let i = 0; i < s.length; i += 1) {
        const ch = s[i];
        if (inQuotes) {
          if (ch === "\"") {
            if (s[i + 1] === "\"") { cur += "\""; i += 1; }
            else inQuotes = false;
          } else cur += ch;
        } else if (ch === "\"" && cur.trim() === "") {
          inQuotes = true;
          cur = "";
        } else if (ch === ",") {
          const item = cur.trim();
          if (item) out.push(item);
          cur = "";
        } else {
          cur += ch;
        }
      }
      const last = cur.trim();
      if (last) out.push(last);
      return out;
    }

    function parseChartSeries(raw) {
      const series = [];
      for (const line of String(raw || "").split(/\r?\n/)) {
        const t = line.trim();
        if (!t) continue;
        const idx = t.lastIndexOf(":");
        if (idx < 0) continue;
        const name = t.slice(0, idx).trim();
        const values = t.slice(idx + 1).split(",").map((v) => v.trim()).filter(Boolean).map(Number).filter(Number.isFinite);
        if (name && values.length > 0) series.push({ name, values });
      }
      return series;
    }

    function parseChartInputs() {
      const rawCats = $("doc-chart-categories")?.value || $("doc-chart-categories")?.textContent || "";
      const categories = parseChartCategories(rawCats);
      const rawSeries = $("doc-chart-series")?.value || $("doc-chart-series")?.textContent || "";
      const series = parseChartSeries(rawSeries);
      return { categories, series, rawCats: String(rawCats).trim(), rawSeries: String(rawSeries).trim() };
    }

    function renderDocChartInto(fig, spec) {
      fig.className = "eo-doc-chart";
      fig.dataset.eoChart = spec.chartType;
      fig.dataset.eoChartTitle = spec.title;
      fig.dataset.eoChartLegend = spec.legend;
      fig.dataset.eoChartCats = spec.rawCats;
      fig.dataset.eoChartSeries = spec.rawSeries;
      fig.dataset.eoChartJson = JSON.stringify({ categories: spec.categories, series: spec.series });
      const cleanAlt = host.__EASYOFFICE_A11Y_CORE__?.cleanAltText || host.__EASYOFFICE_SAVE_PAYLOAD_TABLE__?.cleanAltText;
      const alt = cleanAlt ? cleanAlt(spec.alt) : String(spec.alt || "").replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim().slice(0, 1024);
      if (alt) {
        fig.dataset.eoAlt = alt;
        fig.setAttribute("aria-label", alt);
      } else {
        delete fig.dataset.eoAlt;
        fig.removeAttribute("aria-label");
      }
      const children = [];
      const cap = document.createElement("figcaption");
      const heading = document.createElement("p");
      heading.className = "eo-doc-chart-title";
      heading.textContent = spec.title;
      cap.appendChild(heading);
      children.push(cap);

      const svgApi = host.__EASYOFFICE_SHEET_CHART_SVG__;
      const utils = host.__EASYOFFICE_SHEET_UTILS__;
      if (svgApi?.renderChartSvg && utils?.colIndexToLetters) {
        const map = {};
        map.A1 = { value: "항목", t: "s" };
        spec.categories.forEach((cat, r) => { map["A" + (r + 2)] = { value: cat, t: "s" }; });
        spec.series.forEach((ser, sIdx) => {
          const col = utils.colIndexToLetters(sIdx + 1);
          map[col + "1"] = { value: ser.name, t: "s" };
          spec.categories.forEach((_, r) => {
            const num = Number.isFinite(ser.values[r]) ? ser.values[r] : 0;
            map[col + (r + 2)] = { value: String(num) };
          });
        });
        const svg = svgApi.renderChartSvg({
          document, sheetName: "DocChart", sheetDataStore: { DocChart: map },
          chart: { chartType: spec.chartType, title: spec.title, legend: spec.legend, dataRange: "A1:" + utils.colIndexToLetters(spec.series.length) + (spec.categories.length + 1) },
          width: 460, height: 240,
        });
        if (svg) children.push(svg);
      }

      const table = document.createElement("table");
      table.className = "doc-inline-table eo-doc-chart-data";
      const tbody = document.createElement("tbody");
      const hdr = document.createElement("tr");
      const th0 = document.createElement("td");
      th0.textContent = "항목";
      hdr.appendChild(th0);
      for (const s of spec.series) {
        const td = document.createElement("td");
        td.textContent = s.name;
        hdr.appendChild(td);
      }
      tbody.appendChild(hdr);
      spec.categories.forEach((cat, rIdx) => {
        const tr = document.createElement("tr");
        const c0 = document.createElement("td");
        c0.textContent = cat;
        tr.appendChild(c0);
        for (const s of spec.series) {
          const td = document.createElement("td");
          td.textContent = String(Number.isFinite(s.values[rIdx]) ? s.values[rIdx] : 0);
          tr.appendChild(td);
        }
        tbody.appendChild(tr);
      });
      table.appendChild(tbody);
      children.push(table);
      fig.replaceChildren(...children);
    }

    function openChartDialog(existingFig) {
      bind();
      if (isDocEditBlocked()) return;
      editingChartFig = existingFig?.classList?.contains?.("eo-doc-chart") ? existingFig : null;
      const ds = editingChartFig?.dataset || {};
      const typeSel = $("doc-chart-type");
      const origType = ds.eoChart || "column";
      editingChartOriginalType = editingChartFig ? origType : "";
      if (typeSel) {
        typeSel.value = origType;
        if (typeSel.value !== origType) {
          const opts = Array.from(typeSel.options || typeSel.children || []);
          if (!opts.some((o) => o.value === origType)) typeSel.value = opts[0]?.value || "column";
        }
      }
      if ($("doc-chart-legend")) $("doc-chart-legend").value = CHART_LEGENDS.has(ds.eoChartLegend) ? ds.eoChartLegend : "right";
      if ($("doc-chart-title-input")) $("doc-chart-title-input").value = ds.eoChartTitle || (editingChartFig ? editingChartFig.querySelector(".eo-doc-chart-title")?.textContent || "차트" : "분기별 실적");
      const structured = readChartJson(ds);
      const catsText = structured ? formatChartCategories(structured.categories) : (ds.eoChartCats || "1분기, 2분기, 3분기");
      const seriesText = structured
        ? structured.series.map((s) => s.name + ": " + s.values.join(", ")).join("\n")
        : (ds.eoChartSeries || "실적: 40, 65, 90");
      if ($("doc-chart-categories")) $("doc-chart-categories").value = catsText;
      const seriesEl = $("doc-chart-series");
      if (seriesEl) seriesEl.value = editingChartFig ? seriesText : (seriesEl.value || seriesEl.textContent || seriesText);
      if ($("doc-chart-alt")) $("doc-chart-alt").value = ds.eoAlt || "";
      const delBtn = $("btn-doc-chart-delete");
      if (delBtn) delBtn.hidden = !editingChartFig;
      const st = $("doc-chart-status");
      if (st) st.textContent = "";
      openToolDialog("doc-chart-dialog");
      $("doc-chart-title-input")?.focus?.();
    }

    function applyChartDialog() {
      const editor = $("doc-editor");
      if (!editor || isDocEditBlocked()) {
        editingChartFig = null;
        editingChartOriginalType = "";
        closeDialog?.("doc-chart-dialog");
        return;
      }
      const typeSel = $("doc-chart-type");
      const selVal = typeSel?.value || "";
      const hasOrigOption = editingChartOriginalType && Array.from(typeSel?.options || typeSel?.children || []).some((o) => o.value === editingChartOriginalType);
      const chartType = selVal && (hasOrigOption || !editingChartOriginalType || selVal !== (typeSel?.options?.[0]?.value || "column"))
        ? selVal
        : (editingChartOriginalType || "column");
      const legendRaw = $("doc-chart-legend")?.value || "right";
      const legend = CHART_LEGENDS.has(legendRaw) ? legendRaw : "right";
      const title = String($("doc-chart-title-input")?.value || "").trim() || "차트";
      const { categories, series, rawCats, rawSeries } = parseChartInputs();
      const st = $("doc-chart-status");
      if (categories.length === 0 || series.length === 0) {
        if (st) st.textContent = "항목과 계열 값이 비어 있습니다.";
        return;
      }
      const target = editingChartFig;
      editingChartFig = null;
      editingChartOriginalType = "";
      closeDialog?.("doc-chart-dialog");
      withDocStyleUndo(() => {
        const alt = String($("doc-chart-alt")?.value || "").trim().slice(0, 1024);
        const spec = { chartType, legend, title, categories, series, rawCats, rawSeries, alt };
        if (target && target.parentNode) {
          renderDocChartInto(target, spec);
        } else {
          const fig = document.createElement("figure");
          renderDocChartInto(fig, spec);
          insertBlockAfterCaret(editor, fig);
        }
        computeSmartStats();
        renderModuleOutline(getActiveModule());
      });
      setFeedback?.(target ? "차트 편집 완료" : "차트 삽입 완료");
    }

    function syncFnPreview() {
      const fn = $("doc-fn-name")?.value || "SUM";
      const dir = $("doc-fn-dir")?.value || "ABOVE";
      const prev = $("doc-fn-preview");
      if (prev) prev.textContent = "=" + fn + "(" + dir + ")";
    }

    function openFnWizardDialog() {
      bind();
      const evalBox = $("doc-fn-eval");
      if (evalBox && evalBox.checked === undefined) {
        evalBox.checked = evalBox.getAttribute?.("checked") !== null;
      }
      syncFnPreview();
      const st = $("doc-fn-status");
      const inTable = Boolean(getDocTable()?.selectionAt?.());
      if (st) st.textContent = inTable ? "" : "표 안의 셀을 먼저 선택해야 수식을 삽입할 수 있습니다.";
      openToolDialog("doc-fn-dialog");
      $("btn-doc-fn-ok")?.focus?.();
    }

    function applyFnWizardDialog() {
      const docTable = getDocTable();
      const sel = docTable?.selectionAt?.();
      const st = $("doc-fn-status");
      if (!sel || !sel.from) {
        if (st) st.textContent = "표 안에서 사용";
        return;
      }
      const fn = $("doc-fn-name")?.value || "SUM";
      const dir = $("doc-fn-dir")?.value || "ABOVE";
      const formula = "=" + fn + "(" + dir + ")";
      const autoEval = Boolean($("doc-fn-eval")?.checked);
      closeDialog?.("doc-fn-dialog");
      withDocStyleUndo(() => {
        sel.from.replaceChildren(document.createTextNode(formula));
        if (autoEval) docTable.recalculate();
        computeSmartStats();
      });
      setFeedback?.("표 수식 적용: " + formula);
    }

    function bind() {
      if (bound) return;
      bound = true;
      $("btn-doc-mailmerge-add")?.addEventListener("click", () => {
        const added = addMergeFieldRow("", "");
        added?.keyInput?.focus?.();
      });
      $("btn-doc-mailmerge-token")?.addEventListener("click", insertMergeTokenField);
      $("btn-doc-mailmerge-apply")?.addEventListener("click", applyMailMergeDialog);
      $("btn-doc-mailmerge-all")?.addEventListener("click", applyMailMergeAllRecords);
      $("btn-doc-mailmerge-source")?.addEventListener("click", () => $("doc-mailmerge-file-input")?.click?.());
      $("doc-mailmerge-file-input")?.addEventListener("change", async (ev) => {
        const file = ev.target?.files?.[0];
        if (!file) return;
        ev.target.value = "";
        const maxBytes = host.__EASYOFFICE_DOC_MAILMERGE_DATA__?.MAX_SOURCE_BYTES || (2 * 1024 * 1024);
        if (typeof file.size === "number" && (!Number.isFinite(file.size) || file.size < 0 || file.size > maxBytes)) {
          const st = $("doc-mailmerge-status");
          if (st) st.textContent = "데이터 원본 크기가 2 MiB 한도를 초과했습니다.";
          return;
        }
        const seq = (mergeLoadSeq += 1);
        try {
          if (String(file.name || "").toLowerCase().endsWith(".xlsx")) {
            const buf = new Uint8Array(await file.arrayBuffer());
            if (seq !== mergeLoadSeq) return;
            await loadMergeXlsxBytes(buf, file.name, seq);
          } else {
            const text = await file.text();
            if (seq !== mergeLoadSeq) return;
            loadMergeDataText(text, file.name);
          }
        } catch {
          if (seq !== mergeLoadSeq) return;
          const st = $("doc-mailmerge-status");
          if (st) st.textContent = "데이터 원본을 읽지 못했습니다.";
        }
      });
      $("doc-mailmerge-sheet")?.addEventListener("change", (ev) => {
        if (!mergeWorkbookSheets) return;
        loadMergeWorkbookSheets(mergeWorkbookSheets, ev.target?.value || "");
      });
      $("btn-doc-mailmerge-prev")?.addEventListener("click", () => {
        if (mergeRecords.length === 0) return;
        mergeRecordIdx = (mergeRecordIdx - 1 + mergeRecords.length) % mergeRecords.length;
        syncMergeRecordUi();
      });
      $("btn-doc-mailmerge-next")?.addEventListener("click", () => {
        if (mergeRecords.length === 0) return;
        mergeRecordIdx = (mergeRecordIdx + 1) % mergeRecords.length;
        syncMergeRecordUi();
      });
      $("btn-doc-mailmerge-preview")?.addEventListener("click", () => {
        mergePreviewOn = !mergePreviewOn;
        syncMergePreview();
      });
      $("doc-mailmerge-rows")?.addEventListener("input", () => { if (mergePreviewOn) syncMergePreview(); });
      $("btn-doc-shape-ok")?.addEventListener("click", applyShapeDialog);
      $("btn-doc-shape-delete")?.addEventListener("click", () => {
        const target = editingShapeFig;
        editingShapeFig = null;
        closeDialog?.("doc-shape-dialog");
        if (isDocEditBlocked()) return;
        if (target && target.parentNode) {
          withDocStyleUndo(() => { target.remove(); computeSmartStats(); renderModuleOutline(getActiveModule()); });
          setFeedback?.("도형 삭제 완료");
        }
      });
      $("btn-doc-chart-ok")?.addEventListener("click", applyChartDialog);
      $("btn-doc-chart-delete")?.addEventListener("click", () => {
        const target = editingChartFig;
        editingChartFig = null;
        closeDialog?.("doc-chart-dialog");
        if (isDocEditBlocked()) return;
        if (target && target.parentNode) {
          withDocStyleUndo(() => { target.remove(); computeSmartStats(); renderModuleOutline(getActiveModule()); });
          setFeedback?.("차트 삭제 완료");
        }
      });
      $("doc-editor")?.addEventListener("dblclick", (ev) => {
        const shapeFig = ev.target?.closest?.("figure.eo-doc-shape");
        if (shapeFig && !ev.target?.closest?.(".eo-doc-shape-text")) {
          ev.preventDefault();
          if (isDocEditBlocked()) return;
          openShapeDialog(shapeFig);
          return;
        }
        const chartFig = ev.target?.closest?.("figure.eo-doc-chart");
        if (chartFig) {
          ev.preventDefault();
          if (isDocEditBlocked()) return;
          openChartDialog(chartFig);
        }
      });
      $("doc-fn-name")?.addEventListener("change", syncFnPreview);
      $("doc-fn-dir")?.addEventListener("change", syncFnPreview);
      $("btn-doc-fn-ok")?.addEventListener("click", applyFnWizardDialog);
      const submitOnEnter = (ev, handler) => {
        if (ev.key === "Enter" && !ev.isComposing && !ev.ctrlKey && !ev.metaKey && !ev.altKey && !ev.shiftKey) {
          ev.preventDefault();
          handler();
        }
      };
      $("doc-mailmerge-rows")?.addEventListener("keydown", (ev) => {
        if (ev.target?.tagName === "INPUT") submitOnEnter(ev, applyMailMergeDialog);
      });
      ["doc-shape-text", "doc-shape-w", "doc-shape-h", "doc-shape-alt"].forEach((id) =>
        $(id)?.addEventListener("keydown", (ev) => submitOnEnter(ev, applyShapeDialog))
      );
      ["doc-chart-title-input", "doc-chart-categories", "doc-chart-alt"].forEach((id) =>
        $(id)?.addEventListener("keydown", (ev) => submitOnEnter(ev, applyChartDialog))
      );
      const cancelMm = () => {
        mergeLoadSeq += 1;
        pendingMailMergeRun = null;
        closeDialog?.("doc-mailmerge-dialog");
      };
      const picker = host.__EASYOFFICE_COLOR_PICKER__;
      for (const id of ["doc-shape-fill", "doc-shape-stroke"]) {
        const hostEl = $(id + "-host");
        const input = $(id);
        if (!hostEl || !input) continue;
        if (picker?.setupColorPicker && hostEl.querySelector?.("[data-color-toggle]") && hostEl.querySelector?.(".sb-hl-palette")) {
          picker.setupColorPicker(hostEl, (color) => {
            if (color) syncShapeSwatch(id);
          });
        } else {
          input.addEventListener?.("change", () => syncShapeSwatch(id));
        }
        syncShapeSwatch(id);
      }
      $("doc-mailmerge-dialog")?.querySelectorAll?.("[data-dialog-close]").forEach((b) => b.addEventListener("click", cancelMm));
      $("doc-mailmerge-dialog")?.addEventListener("close", () => {
        mergeLoadSeq += 1;
        pendingMailMergeRun = null;
      });
      host.__EASYOFFICE_DOC_FORM_CONTROLS__?.bindEditorInteractions?.(document, { document, runs: typeof getDocRuns === "function" ? getDocRuns() : null });
      const editorEl = $("doc-editor");
      if (editorEl && typeof host.MutationObserver === "function" && editorEl.dataset.eoChartWatch !== "1") {
        editorEl.dataset.eoChartWatch = "1";
        let queued = false;
        const obs = new host.MutationObserver(() => {
          if (queued) return;
          queued = true;
          (host.requestAnimationFrame ?? ((fn) => host.setTimeout(fn, 16)))(() => {
            queued = false;
            obs.disconnect();
            hydrateDocCharts(editorEl);
            obs.observe(editorEl, { childList: true, subtree: true });
          });
        });
        obs.observe(editorEl, { childList: true, subtree: true });
        hydrateDocCharts(editorEl);
      }
    }

    function hydrateDocCharts(root) {
      if (!root?.querySelectorAll) return;
      for (const fig of root.querySelectorAll("figure.eo-doc-chart")) {
        if (fig.querySelector("svg")) continue;
        const ds = fig.dataset || {};
        const structured = readChartJson(ds);
        const cats = structured ? structured.categories : parseChartCategories(ds.eoChartCats || "");
        const series = structured ? structured.series : parseChartSeries(ds.eoChartSeries || "");
        if (cats.length === 0 || series.length === 0) continue;
        renderDocChartInto(fig, {
          chartType: ds.eoChart || "column",
          legend: CHART_LEGENDS.has(ds.eoChartLegend) ? ds.eoChartLegend : "right",
          title: ds.eoChartTitle || "차트",
          categories: cats,
          series,
          rawCats: formatChartCategories(cats),
          rawSeries: ds.eoChartSeries || series.map((s) => s.name + ": " + s.values.join(", ")).join("\n"),
          alt: ds.eoAlt || "",
        });
      }
    }

    bind();

    return {
      openMailMergeDialog,
      loadMergeDataText,
      loadMergeWorkbookSheets,
      loadMergeXlsxBytes,
      hydrateDocCharts,
      mergeTokensInDom,
      openShapeDialog,
      openChartDialog,
      openFnWizardDialog,
    };
  }

  host.__EASYOFFICE_CREATE_DOC_DIALOGS_EXT__ = createDocDialogsExt;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
