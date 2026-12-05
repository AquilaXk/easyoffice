(function (host) {
  "use strict";

  // 데이터 > 예측 > 가상 분석 > 시나리오 관리자 (PD-464): 시나리오 목록, 추가·편집(이름·변경 셀·설명·변경 금지·숨김과 시나리오 값),
  // 삭제, 표시(변경 셀에 값을 씀), 요약(새 시트 `시나리오 요약`). 시나리오는 시트 이름별로 기억하고(`scenariosOf`) 파일 저장은
  // 시트 `<scenarios>`가 맡는다. 한도는 공식 도움말과 같이 시나리오당 변경 셀 32개. 요약의 결과 셀 값은 엔진이 시나리오마다 계산한다.
  // `병합`과 `시나리오 피벗 테이블 보고서`는 없다.
  const MAX_CHANGING_CELLS = 32;
  const MAX_SCENARIOS = 256;
  const SUMMARY_SHEET = "시나리오 요약";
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

    // ---- 요약 ----
    function openSummary() {
      if (scenariosOf(getActiveSheetName()).length === 0) return say(MESSAGES.pick);
      const at = getRange();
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
      const edits = summaryEdits(scenarios, changing, parsed.refs, answer, map);
      kit.closeDialog("sheet-scenario-summary-dialog");
      kit.closeDialog("sheet-scenario-dialog");
      const tabs = getTabs();
      if (!(await tabs.insert())) return false;
      await tabs.rename(getActiveSheetName(), SUMMARY_SHEET);
      const done = await applyCellEdits(edits, "시나리오 요약");
      say(done ? "시나리오 요약: " + scenarios.length + "개" : MESSAGES.protectedCell);
      return done;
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
      $("btn-sheet-scenario-show")?.addEventListener("click", () => void show());
      $("btn-sheet-scenario-summary")?.addEventListener("click", openSummary);
      $("btn-sheet-scenario-edit-ok")?.addEventListener("click", toValues);
      $("btn-sheet-scenario-values-ok")?.addEventListener("click", saveScenario);
      $("btn-sheet-scenario-summary-ok")?.addEventListener("click", () => void summarize());
      return true;
    }

    return {
      open: openList,
      actions: { "scenario-manager": () => Promise.resolve(openList()) },
    };
  }

  host.__EASYOFFICE_CREATE_SHEET_SCENARIO_UI__ = createSheetScenarioUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
