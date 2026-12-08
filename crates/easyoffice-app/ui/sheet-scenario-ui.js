(function (host) {
  "use strict";

  // 데이터 > 예측 > 가상 분석 > 시나리오 관리자 (PD-464, PD-476): 시나리오 목록, 추가·편집(이름·변경 셀·설명·변경 금지·숨김과 시나리오 값),
  // 삭제, 표시(변경 셀에 값을 씀), 병합(같은 통합 문서 다른 시트·외부 XLSX/ODS 통합 문서), 요약(`시나리오 요약` / `시나리오 피벗 테이블`).
  // 시나리오는 시트 이름별로 기억하고(`scenariosOf`) 파일 저장은 XLSX `<scenarios>`·ODS `table:scenario`가 맡는다.
  const MAX_CHANGING_CELLS = 32;
  const MAX_SCENARIOS = 256;
  const MAX_MERGE_FILE_BYTES = 10 * 1024 * 1024;
  const SUMMARY_SHEET = "시나리오 요약";
  const PIVOT_SHEET = "시나리오 피벗 테이블";
  const MESSAGES = {
    name: "시나리오 이름을 입력하세요",
    twice: "같은 이름의 시나리오가 있습니다",
    cells: "변경 셀이 올바르지 않습니다",
    tooMany: "변경 셀은 " + MAX_CHANGING_CELLS + "개까지입니다",
    limit: "시나리오는 " + MAX_SCENARIOS + "개까지입니다",
    results: "결과 셀이 올바르지 않습니다",
    pick: "시나리오를 고르세요",
    locked: "변경 금지인 시나리오는 보호된 시트에서 바꿀 수 없습니다",
    protectedCell: "보호된 칸은 바꿀 수 없습니다",
    dropped: "계산하는 동안 시트가 바뀌어 요약을 만들지 않았습니다",
    mergeNoSheet: "병합할 시트를 선택하세요",
    mergeEmpty: "선택한 시트에 시나리오가 없습니다",
    mergeFileSize: "파일 크기가 상한(10 MiB)을 초과했습니다",
    mergeFileExt: "XLSX 또는 ODS 파일만 병합할 수 있습니다",
    mergeDecode: "통합 문서를 읽지 못했습니다",
  };

  function createSheetScenarioUi(deps) {
    const { document, kit, say, getRange, getActiveSheetName, commitIfEditing, snapshotDomSheetCells, applyCellEdits, engine, getTabs } = deps;
    const names = host.__EASYOFFICE_SHEET_NAMES__;
    const refsApi = host.__EASYOFFICE_SHEET_REFS__;
    const protectApi = host.__EASYOFFICE_SHEET_PROTECT__;
    const { $, note } = kit;
    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    let selected = -1;
    let draft = null;
    let mergeBook = null;
    let bound = false;

    // 시나리오는 시트의 배치 자료(`whatIf`)에 두어 저장·다시 열기와 시트 복사·이름 바꾸기를 따라간다.
    const scenariosOf = (sheet) => layoutApi.whatIfOf(sheet)?.scenarios ?? [];
    const storeScenarios = (sheet, list) => layoutApi.setWhatIf(sheet, { dataTables: [], ...layoutApi.whatIfOf(sheet), scenarios: list });
    const absolute = (ref) => "$" + ref.replace(/^([A-Z]+)(\d+)$/, "$1$$$2");

    // `A1, B2:B3` 꼴의 변경 셀을 칸 목록으로(한도를 넘으면 펼치지 않고 null).
    function parseCells(text) {
      const refs = [];
      for (const part of String(text).split(",")) {
        const at = names.parseAddress(part);
        if (!at) return { error: "cells" };
        if ((at.r2 - at.r1 + 1) * (at.c2 - at.c1 + 1) > MAX_CHANGING_CELLS - refs.length) return { error: "tooMany" };
        for (let r = at.r1; r <= at.r2; r += 1) for (let c = at.c1; c <= at.c2; c += 1) refs.push(refsApi.refOf(r, c));
      }
      return refs.length > 0 ? { refs } : { error: "cells" };
    }

    const guard = (scenario) => !(scenario?.locked && protectApi?.isOn?.(getActiveSheetName())) || (say(MESSAGES.locked), false);

    function paintList() {
      const list = $("sheet-scenario-list");
      list.replaceChildren();
      scenariosOf(getActiveSheetName()).forEach((scenario, i) => {
        if (scenario.hidden && protectApi?.isOn?.(getActiveSheetName())) return;
        const item = document.createElement("li");
        item.setAttribute("role", "option");
        item.setAttribute("aria-selected", i === selected ? "true" : "false");
        item.textContent = scenario.name;
        item.addEventListener("click", () => {
          selected = i;
          paintList();
        });
        list.appendChild(item);
      });
      const current = scenariosOf(getActiveSheetName())[selected];
      $("sheet-scenario-cells-note").textContent = current ? "변경 셀: " + current.cells.map((c) => absolute(c.ref)).join(", ") : "";
      $("sheet-scenario-comment-note").textContent = current?.comment ? "설명: " + current.comment : "";
    }

    function openList() {
      commitIfEditing();
      bound ||= bind();
      selected = -1;
      paintList();
      kit.openDialog("sheet-scenario-dialog");
      return true;
    }

    // ---- 추가·편집 ----
    function openEdit(scenario) {
      draft = { edit: scenario ?? null };
      kit.setVal("sheet-scenario-name", scenario?.name ?? "");
      const at = getRange();
      kit.setVal("sheet-scenario-changing", scenario ? scenario.cells.map((c) => c.ref).join(",") : refsApi.refOf(at.r1, at.c1) + (at.r1 === at.r2 && at.c1 === at.c2 ? "" : ":" + refsApi.refOf(at.r2, at.c2)));
      kit.setVal("sheet-scenario-comment", scenario?.comment ?? "");
      kit.setChecked("sheet-scenario-locked", scenario ? scenario.locked : true);
      kit.setChecked("sheet-scenario-hidden", scenario?.hidden ?? false);
      note("sheet-scenario-edit-status", "");
      kit.openDialog("sheet-scenario-edit-dialog");
    }

    function toValues() {
      const sheet = getActiveSheetName();
      const name = kit.val("sheet-scenario-name").trim();
      if (!name) return note("sheet-scenario-edit-status", MESSAGES.name);
      const others = scenariosOf(sheet).filter((s) => s !== draft.edit);
      if (others.some((s) => names.fold(s.name) === names.fold(name))) return note("sheet-scenario-edit-status", MESSAGES.twice);
      if (!draft.edit && others.length >= MAX_SCENARIOS) return note("sheet-scenario-edit-status", MESSAGES.limit);
      const parsed = parseCells(kit.val("sheet-scenario-changing"));
      if (parsed.error) return note("sheet-scenario-edit-status", MESSAGES[parsed.error]);
      const map = snapshotDomSheetCells();
      const previous = new Map((draft.edit?.cells ?? []).map((c) => [c.ref, c.value]));
      draft.fields = { name, user: draft.edit?.user ?? "", comment: kit.val("sheet-scenario-comment").trim(), locked: kit.checked("sheet-scenario-locked"), hidden: kit.checked("sheet-scenario-hidden") };
      draft.refs = parsed.refs;
      kit.closeDialog("sheet-scenario-edit-dialog");
      const box = $("sheet-scenario-values");
      box.replaceChildren();
      parsed.refs.forEach((ref, i) => {
        const row = document.createElement("div");
        row.className = "dialog-row";
        const label = document.createElement("label");
        label.className = "dialog-label";
        label.htmlFor = "sheet-scenario-value-" + i;
        label.textContent = ref + ":";
        const input = document.createElement("input");
        input.id = "sheet-scenario-value-" + i;
        input.className = "dialog-text-input";
        input.type = "text";
        input.autocomplete = "off";
        input.value = previous.get(ref) ?? (map[ref]?.formula || map[ref]?.value || "");
        row.appendChild(label);
        row.appendChild(input);
        box.appendChild(row);
      });
      kit.openDialog("sheet-scenario-values-dialog");
      return true;
    }

    function saveScenario() {
      const sheet = getActiveSheetName();
      const cells = draft.refs.map((ref, i) => ({ ref, value: kit.val("sheet-scenario-value-" + i) }));
      const scenario = { ...draft.fields, cells };
      const list = scenariosOf(sheet).slice();
      const at = draft.edit ? list.indexOf(draft.edit) : -1;
      if (at >= 0) list[at] = scenario;
      else list.push(scenario);
      storeScenarios(sheet, list);
      kit.closeDialog("sheet-scenario-values-dialog");
      selected = at >= 0 ? at : list.length - 1;
      paintList();
      kit.openDialog("sheet-scenario-dialog");
      return true;
    }

    // ---- 삭제·표시 ----
    function remove() {
      const sheet = getActiveSheetName();
      const scenario = scenariosOf(sheet)[selected];
      if (!scenario) return say(MESSAGES.pick);
      if (!guard(scenario)) return false;
      storeScenarios(sheet, scenariosOf(sheet).filter((s) => s !== scenario));
      selected = -1;
      paintList();
      return true;
    }

    async function show() {
      const scenario = scenariosOf(getActiveSheetName())[selected];
      if (!scenario) return say(MESSAGES.pick);
      const done = await applyCellEdits(scenario.cells.map((c) => (c.value.startsWith("=") ? { ref: c.ref, value: "", formula: c.value } : { ref: c.ref, value: c.value, formula: "" })), "시나리오 표시");
      say(done ? "시나리오 표시: " + scenario.name : MESSAGES.protectedCell);
      return done;
    }

    // ---- 병합 ----
    function allWorkbookSheets() {
      const tabs = getTabs?.();
      return [...(tabs?.shownSheets?.() ?? []), ...(tabs?.hiddenSheets?.() ?? [])];
    }

    function populateMergeSheets() {
      const active = getActiveSheetName();
      const opts = [];
      if (mergeBook) {
        for (const [sh, list] of mergeBook.sheets.entries()) {
          opts.push([sh, sh + " (" + list.length + "개)"]);
        }
      } else {
        for (const sh of allWorkbookSheets()) {
          if (names.fold(sh) === names.fold(active)) continue;
          const count = scenariosOf(sh).length;
          opts.push([sh, sh + " (" + count + "개)"]);
        }
      }
      const selectEl = $("sheet-scenario-merge-sheet");
      if (selectEl) {
        selectEl.replaceChildren();
        for (const [value, label] of opts) {
          const opt = document.createElement("option");
          opt.value = value;
          opt.textContent = label;
          selectEl.appendChild(opt);
        }
        host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect?.(selectEl);
      }
      kit.setSelect("sheet-scenario-merge-sheet", opts[0]?.[0] ?? "");
      const bookEl = $("sheet-scenario-merge-book");
      if (bookEl) bookEl.textContent = mergeBook ? mergeBook.name : "현재 통합 문서";
      note("sheet-scenario-merge-status", opts.length === 0 ? MESSAGES.mergeEmpty : "");
    }

    function openMerge() {
      mergeBook = null;
      populateMergeSheets();
      kit.closeDialog("sheet-scenario-dialog");
      kit.openDialog("sheet-scenario-merge-dialog");
      return true;
    }

    async function loadMergeFile(file) {
      if (!file) return false;
      const ext = String(file.name || "").split(".").pop()?.toLowerCase() ?? "";
      if (ext !== "xlsx" && ext !== "ods") return note("sheet-scenario-merge-status", MESSAGES.mergeFileExt);
      if (typeof file.size === "number" && file.size > MAX_MERGE_FILE_BYTES) {
        return note("sheet-scenario-merge-status", MESSAGES.mergeFileSize);
      }
      const invoke = deps.invokeIpc || host.__EASYOFFICE_INVOKE_BACKEND__;
      if (typeof invoke !== "function") return note("sheet-scenario-merge-status", MESSAGES.mergeDecode);
      note("sheet-scenario-merge-status", "읽는 중…");
      try {
        const buf = await file.arrayBuffer();
        const bytes = new Uint8Array(buf);
        if (bytes.byteLength === 0 || bytes.byteLength > MAX_MERGE_FILE_BYTES) {
          return note("sheet-scenario-merge-status", MESSAGES.mergeFileSize);
        }
        const encodeB64 = host.__EASYOFFICE_SHEET_UTILS__?.bytesToBase64;
        if (typeof encodeB64 !== "function") return note("sheet-scenario-merge-status", MESSAGES.mergeDecode);
        const reply = await invoke("convert_document_format", JSON.stringify({
          action: "decode",
          fileName: file.name,
          sourceBase64: encodeB64(bytes),
        }));
        if (!reply || reply.status !== "OK" || reply.module !== "SHEET") {
          return note("sheet-scenario-merge-status", reply?.error || MESSAGES.mergeDecode);
        }
        const sheets = new Map();
        for (const sh of Array.isArray(reply.sheets) ? reply.sheets : []) {
          const list = Array.isArray(sh?.whatIf?.scenarios) ? sh.whatIf.scenarios : [];
          sheets.set(String(sh?.name || ""), list);
        }
        mergeBook = { name: file.name, sheets };
        populateMergeSheets();
        return true;
      } catch {
        return note("sheet-scenario-merge-status", MESSAGES.mergeDecode);
      }
    }

    const MAX_TEXT_CHARS = 255;
    const clampText = (text) => [...String(text ?? "")].slice(0, MAX_TEXT_CHARS).join("");

    function uniqueScenarioName(existing, base, srcSheet) {
      const cleanBase = clampText(base);
      const taken = new Set(existing.map((s) => names.fold(s.name)));
      if (!taken.has(names.fold(cleanBase))) return cleanBase;
      const suffix = " (" + clampText(srcSheet) + ")";
      const baseChars = [...cleanBase];
      const fit = (end) => {
        const endChars = [...end];
        const keep = Math.max(1, MAX_TEXT_CHARS - endChars.length);
        return baseChars.slice(0, keep).join("") + endChars.slice(0, MAX_TEXT_CHARS - 1).join("");
      };
      const tagged = fit(suffix);
      if (!taken.has(names.fold(tagged))) return tagged;
      for (let i = 2; i <= MAX_SCENARIOS + 2; i += 1) {
        const candidate = fit(suffix + " " + i);
        if (!taken.has(names.fold(candidate))) return candidate;
      }
      return fit(" " + Date.now());
    }

    function confirmMerge() {
      const srcSheet = kit.val("sheet-scenario-merge-sheet");
      if (!srcSheet) return note("sheet-scenario-merge-status", MESSAGES.mergeNoSheet);
      const source = mergeBook ? (mergeBook.sheets.get(srcSheet) ?? []) : scenariosOf(srcSheet);
      if (source.length === 0) return note("sheet-scenario-merge-status", MESSAGES.mergeEmpty);
      const targetSheet = getActiveSheetName();
      const target = scenariosOf(targetSheet).slice();
      if (target.length + source.length > MAX_SCENARIOS) {
        return note("sheet-scenario-merge-status", MESSAGES.limit);
      }
      let added = 0;
      for (const raw of source) {
        const rawCells = Array.isArray(raw?.cells) ? raw.cells : [];
        if (rawCells.length === 0 || rawCells.length > MAX_CHANGING_CELLS) continue;
        const cells = [];
        let ok = true;
        for (const c of rawCells) {
          const at = names.parseAddress(String(c?.ref || ""));
          if (!at || at.r1 !== at.r2 || at.c1 !== at.c2) {
            ok = false;
            break;
          }
          cells.push({ ref: refsApi.refOf(at.r1, at.c1), value: clampText(c?.value ?? "") });
        }
        if (!ok) continue;
        const name = uniqueScenarioName(target, String(raw?.name || "시나리오").trim() || "시나리오", srcSheet);
        target.push({
          name,
          user: clampText(raw?.user ?? ""),
          comment: clampText(raw?.comment ?? ""),
          locked: Boolean(raw?.locked),
          hidden: Boolean(raw?.hidden),
          cells,
        });
        added += 1;
      }
      if (added === 0) return note("sheet-scenario-merge-status", MESSAGES.mergeEmpty);
      storeScenarios(targetSheet, target);
      kit.closeDialog("sheet-scenario-merge-dialog");
      selected = target.length - 1;
      paintList();
      kit.openDialog("sheet-scenario-dialog");
      say("시나리오 병합: " + added + "개");
      return true;
    }

    // ---- 요약·피벗 테이블 보고서 ----
    function nextUniqueSheetName(tabs, base) {
      const taken = new Set([...(tabs.shownSheets?.() ?? []), ...(tabs.hiddenSheets?.() ?? [])].map((s) => names.fold(s)));
      if (!taken.has(names.fold(base))) return base;
      for (let i = 2; i <= 999; i += 1) {
        const candidate = base + " " + i;
        if (!taken.has(names.fold(candidate))) return candidate;
      }
      return base + " " + Date.now();
    }

    function openSummary() {
      if (scenariosOf(getActiveSheetName()).length === 0) return say(MESSAGES.pick);
      const at = getRange();
      kit.setChecked("sheet-scenario-type-summary", true);
      kit.setChecked("sheet-scenario-type-pivot", false);
      kit.setVal("sheet-scenario-results", refsApi.refOf(at.r1, at.c1));
      note("sheet-scenario-summary-status", "");
      kit.openDialog("sheet-scenario-summary-dialog");
      return true;
    }

    async function summarize() {
      const sheet = getActiveSheetName();
      const scenarios = scenariosOf(sheet);
      const parsed = parseCells(kit.val("sheet-scenario-results"));
      if (parsed.error) return note("sheet-scenario-summary-status", MESSAGES.results);
      const isPivot = kit.checked("sheet-scenario-type-pivot");
      note("sheet-scenario-summary-status", "계산 중…");
      let answer;
      try {
        answer = await engine.run(
          {
            op: "scenarioSummary",
            results: parsed.refs,
            scenarios: scenarios.map((s) => ({ name: s.name, changes: s.cells.map((c) => ({ cell: c.ref, value: c.value })) })),
          },
          { dialogId: "sheet-scenario-summary-dialog" }
        );
      } catch (err) {
        return note("sheet-scenario-summary-status", String(err.message || err));
      }
      // 계산하는 동안 대화상자를 닫았거나 시트가 바뀌었으면 요약 시트를 만들지 않는다.
      if (answer === null) return note("sheet-scenario-summary-status", MESSAGES.dropped);
      const map = snapshotDomSheetCells();
      const changing = [...new Set(scenarios.flatMap((s) => s.cells.map((c) => c.ref)))];
      const edits = isPivot
        ? pivotReportEdits(scenarios, changing, parsed.refs, answer)
        : summaryEdits(scenarios, changing, parsed.refs, answer, map);
      kit.closeDialog("sheet-scenario-summary-dialog");
      kit.closeDialog("sheet-scenario-dialog");
      const tabs = getTabs();
      const targetName = nextUniqueSheetName(tabs, isPivot ? PIVOT_SHEET : SUMMARY_SHEET);
      if (!(await tabs.insert())) return false;
      await tabs.rename(getActiveSheetName(), targetName);
      const done = await applyCellEdits(edits, isPivot ? PIVOT_SHEET : SUMMARY_SHEET);
      say(done ? (isPivot ? "시나리오 피벗 테이블: " : "시나리오 요약: ") + scenarios.length + "개" : MESSAGES.protectedCell);
      return done;
    }

    // 시나리오 피벗 테이블 보고서 시트 칸(PD-476): 1행 변경 셀 머리글, 3~4행 결과 셀 열 머리글, 5행부터 시나리오 행 + 총합계 행.
    function pivotReportEdits(scenarios, changing, results, answer) {
      const edits = [];
      const put = (row, col, value, formula = "") => {
        if (formula) edits.push({ ref: refsApi.refOf(row, col), value: "", formula });
        else if (value !== "") edits.push({ ref: refsApi.refOf(row, col), value: String(value), formula: "" });
      };
      put(1, 1, "변경 셀");
      put(1, 2, changing.map(absolute).join(", "));
      put(3, 1, "결과 셀");
      put(3, 2, "값");
      put(4, 1, "시나리오");
      results.forEach((ref, k) => put(4, 2 + k, absolute(ref)));
      const firstDataRow = 5;
      scenarios.forEach((s, i) => {
        const row = firstDataRow + i;
        put(row, 1, s.name);
        results.forEach((_, k) => put(row, 2 + k, answer.scenarios[i][k]));
      });
      const totalRow = firstDataRow + scenarios.length;
      put(totalRow, 1, "총합계");
      if (scenarios.length > 0) {
        results.forEach((_, k) => {
          const col = 2 + k;
          const from = refsApi.refOf(firstDataRow, col);
          const to = refsApi.refOf(totalRow - 1, col);
          put(totalRow, col, "", "=SUM(" + from + ":" + to + ")");
        });
      }
      return edits;
    }

    // 요약 시트 칸. B열이 이름 칸, C열이 셀, D열이 현재 값, E열부터 시나리오 순서다.
    function summaryEdits(scenarios, changing, results, answer, map) {
      const edits = [];
      const put = (row, col, value) => value !== "" && edits.push({ ref: refsApi.refOf(row, col), value: String(value), formula: "" });
      const current = (ref) => map[ref]?.value ?? "";
      put(2, 2, "시나리오 요약");
      put(3, 4, "현재 값:");
      scenarios.forEach((s, i) => put(3, 5 + i, s.name));
      let row = 4;
      put(row, 2, "변경 셀:");
      for (const ref of changing) {
        row += 1;
        put(row, 3, absolute(ref));
        put(row, 4, current(ref));
        scenarios.forEach((s, i) => put(row, 5 + i, s.cells.find((c) => c.ref === ref)?.value ?? current(ref)));
      }
      row += 2;
      put(row, 2, "결과 셀:");
      results.forEach((ref, k) => {
        row += 1;
        put(row, 3, absolute(ref));
        put(row, 4, answer.current[k]);
        scenarios.forEach((_, i) => put(row, 5 + i, answer.scenarios[i][k]));
      });
      put(row + 2, 2, "참고: 현재 값 열은 시나리오 요약 보고서가 작성될 때의 변경 셀 값을 나타냅니다.");
      return edits;
    }

    function bind() {
      $("btn-sheet-scenario-add")?.addEventListener("click", () => {
        kit.closeDialog("sheet-scenario-dialog");
        openEdit(null);
      });
      $("btn-sheet-scenario-edit")?.addEventListener("click", () => {
        const scenario = scenariosOf(getActiveSheetName())[selected];
        if (!scenario) return say(MESSAGES.pick);
        if (!guard(scenario)) return false;
        kit.closeDialog("sheet-scenario-dialog");
        return openEdit(scenario);
      });
      $("btn-sheet-scenario-delete")?.addEventListener("click", remove);
      $("btn-sheet-scenario-merge")?.addEventListener("click", openMerge);
      $("btn-sheet-scenario-merge-pick")?.addEventListener("click", () => $("sheet-scenario-merge-file")?.click());
      $("btn-sheet-scenario-merge-current")?.addEventListener("click", () => {
        mergeBook = null;
        populateMergeSheets();
      });
      $("sheet-scenario-merge-file")?.addEventListener("change", (ev) => {
        const file = ev.target?.files?.[0];
        if (file) void loadMergeFile(file);
        if (ev.target) ev.target.value = "";
      });
      $("btn-sheet-scenario-merge-ok")?.addEventListener("click", confirmMerge);
      $("btn-sheet-scenario-show")?.addEventListener("click", () => void show());
      $("btn-sheet-scenario-summary")?.addEventListener("click", openSummary);
      $("btn-sheet-scenario-edit-ok")?.addEventListener("click", toValues);
      $("btn-sheet-scenario-values-ok")?.addEventListener("click", saveScenario);
      $("btn-sheet-scenario-summary-ok")?.addEventListener("click", () => void summarize());
      return true;
    }

    return {
      open: openList,
      openMerge,
      actions: { "scenario-manager": () => Promise.resolve(openList()) },
    };
  }

  host.__EASYOFFICE_CREATE_SHEET_SCENARIO_UI__ = createSheetScenarioUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
