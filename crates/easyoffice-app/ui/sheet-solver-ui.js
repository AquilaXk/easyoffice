(function (host) {
  "use strict";

  // 데이터 > 분석 > 해 찾기 (PD-464): `해 찾기 매개 변수` 대화상자(목표 설정, 최대·최소·지정값, 변수 셀 변경, 제한 조건에 종속 추가·변경·삭제,
  // 제한되지 않는 변수를 음이 아닌 수로 설정, 해법 선택 GRG 비선형·단순 LP)와 `해 찾기 결과`(해 보존·원래 값 복원). 계산은 엔진이 하고(취소 가능,
  // 이 화면은 막히지 않는다), 설정은 시트 범위의 정의된 이름 `solver_*`에 저장해 파일과 함께 간다(공식 방식). 이름 짝: `solver_opt`(목표 셀),
  // `solver_typ`(1 최대·2 최소·3 지정값), `solver_val`, `solver_adj`(변수 셀), `solver_num`, `solver_lhsN`·`solver_relN`·`solver_rhsN`
  // (관계 1 <=, 2 =, 3 >=, 4 int, 5 bin), `solver_eng`(1 GRG 비선형, 2 단순 LP), `solver_neg`(1이면 음이 아닌 수).
  const RELATIONS = [["<=", 1, "<="], ["=", 2, "="], [">=", 3, ">="], ["int", 4, "정수"], ["bin", 5, "이진"]];
  const METHODS = [["grg", 1, "GRG 비선형"], ["lp", 2, "단순 LP"]];
  const MAX_CONSTRAINTS = 100;
  const MAX_ITERATIONS = 10000;
  const DEFAULT_OPTIONS = { precision: 1e-6, convergence: 1e-4, maxIterations: 100, integerTolerance: 0.01, autoScaling: false };
  const OUTCOMES = {
    optimal: "해 찾기에서 해를 찾았습니다. 모든 제한 조건과 최적 상태가 만족되었습니다.",
    converged: "해 찾기에서 현재 해를 찾았습니다. 모든 제한 조건이 만족되었습니다.",
    limit: "해 찾기가 계산 한도에 도달해 멈췄습니다. 지금까지 찾은 값입니다.",
    infeasible: "해 찾기에서 실행 가능한 해를 찾을 수 없습니다.",
    unbounded: "목표 셀 값이 수렴하지 않습니다.",
    notLinear: "해 찾기에서 선형 모델 조건을 만족하지 않습니다. 해법을 GRG 비선형으로 바꿔 보세요.",
    cancelled: "사용자가 해 찾기를 중지했습니다.",
  };
  const MESSAGES = {
    objective: "목표 설정 셀이 올바르지 않습니다",
    goal: "지정값이 올바르지 않습니다",
    vars: "변수 셀이 올바르지 않습니다",
    constraint: "제한 조건이 올바르지 않습니다",
    tooMany: "제한 조건은 " + MAX_CONSTRAINTS + "줄까지입니다",
    pick: "제한 조건을 고르세요",
    protectedCell: "보호된 칸은 바꿀 수 없습니다",
    optPrecision: "제한 조건 정밀도는 1e-12~1 사이 숫자여야 합니다",
    optConvergence: "수렴 값은 1e-12~1 사이 숫자여야 합니다",
    optIterations: "반복 횟수는 1~" + MAX_ITERATIONS + " 사이 정수여야 합니다",
    optIntTol: "정수 최적성(%)은 0~100 사이 숫자여야 합니다",
  };

  const quoteSheet = (sheet) => "'" + sheet.replaceAll("'", "''") + "'";
  const absolute = (text) => text.replace(/\b([A-Za-z]{1,3})(\d+)\b/g, "$$$1$$$2");
  const plain = (refersTo) => String(refersTo ?? "").replace(/^=/, "").replace(/^(?:'(?:[^']|'')*'|[^!]+)!/, "").replaceAll("$", "");
  const fmtNum = (n) => (typeof n === "number" && Number.isFinite(n) ? String(n) : "");

  function createSheetSolverUi(deps) {
    const { document, kit, say, getRange, getActiveSheetName, commitIfEditing, applyCellEdits, engine, getTabs } = deps;
    const names = host.__EASYOFFICE_SHEET_NAMES__;
    const refsApi = host.__EASYOFFICE_SHEET_REFS__;
    const { $, note } = kit;
    let model = null;
    let pending = null;
    let job = null;
    let selected = -1;
    let bound = false;

    // ---- 설정 <-> 이름 ----
    // 우리가 읽고 쓰는 이름만 내 것이다(PD-476: solver_pre/cvg/itr/tol/scl 포함).
    const KNOWN = /^solver_(?:opt|typ|val|adj|num|eng|neg|pre|cvg|itr|tol|scl|(?:lhs|rel|rhs)\d+)$/i;
    const isOwn = (def, sheet) => KNOWN.test(def.name) && def.scope && names.fold(def.scope) === names.fold(sheet);

    function loadModel(sheet) {
      const byName = new Map(names.getAll().filter((d) => isOwn(d, sheet)).map((d) => [d.name.toLowerCase(), plain(d.refersTo)]));
      const fresh = { objective: "", goal: "max", goalValue: "", vars: "", constraints: [], method: "grg", nonNegative: true, options: { ...DEFAULT_OPTIONS } };
      if (byName.size === 0) return fresh;
      const code = (key) => Number(byName.get(key) ?? 0);
      const optNum = (key, fallback, min, max) => {
        if (!byName.has(key)) return fallback;
        const v = Number(byName.get(key));
        return Number.isFinite(v) && v >= min && v <= max ? v : fallback;
      };
      const count = Math.min(code("solver_num"), MAX_CONSTRAINTS);
      const constraints = [];
      for (let i = 1; i <= count; i += 1) {
        const rel = RELATIONS.find((r) => r[1] === code("solver_rel" + i));
        if (rel && byName.has("solver_lhs" + i)) constraints.push({ lhs: byName.get("solver_lhs" + i), rel: rel[0], rhs: byName.get("solver_rhs" + i) ?? "" });
      }
      return {
        ...fresh,
        objective: byName.get("solver_opt") ?? "",
        goal: { 1: "max", 2: "min", 3: "value" }[code("solver_typ")] ?? "max",
        goalValue: byName.get("solver_val") ?? "",
        vars: byName.get("solver_adj") ?? "",
        constraints,
        method: METHODS.find((m) => m[1] === code("solver_eng"))?.[0] ?? "grg",
        nonNegative: code("solver_neg") !== 0,
        options: {
          precision: optNum("solver_pre", DEFAULT_OPTIONS.precision, 1e-12, 1),
          convergence: optNum("solver_cvg", DEFAULT_OPTIONS.convergence, 1e-12, 1),
          maxIterations: Math.round(optNum("solver_itr", DEFAULT_OPTIONS.maxIterations, 1, MAX_ITERATIONS)),
          integerTolerance: optNum("solver_tol", DEFAULT_OPTIONS.integerTolerance, 0, 1),
          autoScaling: byName.has("solver_scl") ? code("solver_scl") !== 0 : DEFAULT_OPTIONS.autoScaling,
        },
      };
    }

    function saveModel(sheet, m) {
      const ref = (text) => "=" + quoteSheet(sheet) + "!" + absolute(text.replaceAll(" ", ""));
      const opts = m.options ?? DEFAULT_OPTIONS;
      const entries = [
        ["solver_opt", ref(m.objective)],
        ["solver_typ", "=" + { max: 1, min: 2, value: 3 }[m.goal]],
        ["solver_val", "=" + (m.goal === "value" ? m.goalValue : 0)],
        ["solver_adj", ref(m.vars)],
        ["solver_num", "=" + m.constraints.length],
        ["solver_eng", "=" + METHODS.find((x) => x[0] === m.method)[1]],
        ["solver_neg", "=" + (m.nonNegative ? 1 : 0)],
        ["solver_pre", "=" + opts.precision],
        ["solver_cvg", "=" + opts.convergence],
        ["solver_itr", "=" + opts.maxIterations],
        ["solver_tol", "=" + opts.integerTolerance],
        ["solver_scl", "=" + (opts.autoScaling ? 1 : 0)],
      ];
      m.constraints.forEach((c, i) => {
        entries.push(["solver_lhs" + (i + 1), ref(c.lhs)], ["solver_rel" + (i + 1), "=" + RELATIONS.find((r) => r[0] === c.rel)[1]]);
        entries.push(["solver_rhs" + (i + 1), c.rhs === "" ? "=0" : /^[A-Za-z]{1,3}\d+(:[A-Za-z]{1,3}\d+)?$/.test(c.rhs.trim()) ? ref(c.rhs) : "=" + c.rhs]);
      });
      const others = names.getAll().filter((d) => !isOwn(d, sheet));
      names.replaceAll([...others, ...entries.map(([name, refersTo]) => ({ name, scope: sheet, refersTo }))], true);
    }

    // ---- 화면 ----
    const constraintText = (c) => c.lhs + " " + (RELATIONS.find((r) => r[0] === c.rel)?.[2] ?? c.rel) + (c.rel === "int" || c.rel === "bin" ? "" : " " + c.rhs);

    function paintList() {
      const list = $("sheet-solver-list");
      list.replaceChildren();
      model.constraints.forEach((c, i) => {
        const item = document.createElement("li");
        item.setAttribute("role", "option");
        item.setAttribute("aria-selected", i === selected ? "true" : "false");
        item.textContent = constraintText(c);
        item.addEventListener("click", () => {
          selected = i;
          kit.setVal("sheet-solver-c-lhs", c.lhs);
          kit.setSelect("sheet-solver-c-rel", c.rel);
          kit.setVal("sheet-solver-c-rhs", c.rhs);
          paintList();
        });
        list.appendChild(item);
      });
    }

    function readFields() {
      model.objective = kit.val("sheet-solver-objective").trim();
      model.goal = ["max", "min", "value"].find((g) => $("sheet-solver-goal-" + g)?.checked) ?? "max";
      model.goalValue = kit.val("sheet-solver-goal-amount").trim();
      model.vars = kit.val("sheet-solver-vars").trim();
      model.nonNegative = kit.checked("sheet-solver-neg");
      model.method = kit.val("sheet-solver-method") || "grg";
    }

    function open() {
      commitIfEditing();
      bound ||= bind();
      model = loadModel(getActiveSheetName());
      const at = getRange();
      kit.fillOptions("sheet-solver-c-rel", RELATIONS.map((r) => [r[0], r[2]]));
      kit.fillOptions("sheet-solver-method", METHODS.map((m) => [m[0], m[2]]));
      kit.setVal("sheet-solver-objective", model.objective || refsApi.refOf(at.r1, at.c1));
      for (const g of ["max", "min", "value"]) kit.setChecked("sheet-solver-goal-" + g, model.goal === g);
      kit.setVal("sheet-solver-goal-amount", model.goalValue);
      kit.setVal("sheet-solver-vars", model.vars);
      kit.setChecked("sheet-solver-neg", model.nonNegative);
      kit.setSelect("sheet-solver-method", model.method);
      kit.setVal("sheet-solver-c-lhs", "");
      kit.setVal("sheet-solver-c-rhs", "");
      selected = -1;
      paintList();
      note("sheet-solver-status", "");
      $("btn-sheet-solver-stop").hidden = true;
      kit.openDialog("sheet-solver-dialog");
      return true;
    }

    function constraintFromFields() {
      const lhs = kit.val("sheet-solver-c-lhs").trim();
      const rel = kit.val("sheet-solver-c-rel") || "<=";
      const rhs = kit.val("sheet-solver-c-rhs").trim();
      const needsRhs = rel !== "int" && rel !== "bin";
      if (!lhs || !names.parseAddress(lhs) || (needsRhs && (rhs === "" || (!names.parseAddress(rhs) && !Number.isFinite(Number(rhs)))))) return null;
      return { lhs, rel, rhs: needsRhs ? rhs : "" };
    }

    function editConstraint(mode) {
      readFields();
      if (mode === "delete") {
        if (selected < 0) return note("sheet-solver-status", MESSAGES.pick);
        model.constraints.splice(selected, 1);
        selected = -1;
      } else {
        const c = constraintFromFields();
        if (!c) return note("sheet-solver-status", MESSAGES.constraint);
        if (mode === "change" && selected < 0) return note("sheet-solver-status", MESSAGES.pick);
        if (mode === "add" && model.constraints.length >= MAX_CONSTRAINTS) return note("sheet-solver-status", MESSAGES.tooMany);
        if (mode === "add") model.constraints.push(c);
        else model.constraints[selected] = c;
      }
      note("sheet-solver-status", "");
      paintList();
      return true;
    }

    // ---- 옵션 ----
    function openOptions() {
      if (!model) model = loadModel(getActiveSheetName());
      const opts = model.options ?? DEFAULT_OPTIONS;
      kit.setVal("sheet-solver-opt-precision", String(opts.precision));
      kit.setChecked("sheet-solver-opt-autoscale", Boolean(opts.autoScaling));
      kit.setVal("sheet-solver-opt-iterations", String(opts.maxIterations));
      kit.setVal("sheet-solver-opt-int-tol", String(Math.round(opts.integerTolerance * 10000) / 100));
      kit.setVal("sheet-solver-opt-convergence", String(opts.convergence));
      note("sheet-solver-options-status", "");
      kit.openDialog("sheet-solver-options-dialog");
      return true;
    }

    function applyOptions() {
      const precision = Number(kit.val("sheet-solver-opt-precision").trim());
      if (!Number.isFinite(precision) || precision < 1e-12 || precision > 1) return note("sheet-solver-options-status", MESSAGES.optPrecision);
      const convergence = Number(kit.val("sheet-solver-opt-convergence").trim());
      if (!Number.isFinite(convergence) || convergence < 1e-12 || convergence > 1) return note("sheet-solver-options-status", MESSAGES.optConvergence);
      const maxIterations = Number(kit.val("sheet-solver-opt-iterations").trim());
      if (!Number.isInteger(maxIterations) || maxIterations < 1 || maxIterations > MAX_ITERATIONS) return note("sheet-solver-options-status", MESSAGES.optIterations);
      const intPct = Number(kit.val("sheet-solver-opt-int-tol").trim());
      if (!Number.isFinite(intPct) || intPct < 0 || intPct > 100) return note("sheet-solver-options-status", MESSAGES.optIntTol);
      model.options = {
        precision,
        convergence,
        maxIterations,
        integerTolerance: intPct / 100,
        autoScaling: kit.checked("sheet-solver-opt-autoscale"),
      };
      note("sheet-solver-options-status", "");
      kit.closeDialog("sheet-solver-options-dialog");
      return true;
    }

    // ---- 해결 ----
    function request() {
      const target = names.parseAddress(model.objective);
      if (!target || target.r1 !== target.r2 || target.c1 !== target.c2) return { error: "objective" };
      if (model.goal === "value" && (model.goalValue === "" || !Number.isFinite(Number(model.goalValue.replaceAll(",", ""))))) return { error: "goal" };
      if (model.vars === "" || !model.vars.split(",").every((p) => names.parseAddress(p))) return { error: "vars" };
      job = "solve-" + Date.now().toString(36);
      return {
        error: null,
        body: {
          op: "solve",
          job,
          objective: model.objective,
          goal: model.goal === "value" ? { value: Number(model.goalValue.replaceAll(",", "")) } : model.goal,
          variables: model.vars.split(",").map((p) => p.trim()),
          constraints: model.constraints.map((c) => ({ lhs: c.lhs, rel: c.rel, ...(c.rel === "int" || c.rel === "bin" ? {} : { rhs: Number.isFinite(Number(c.rhs)) && c.rhs !== "" ? Number(c.rhs) : c.rhs }) })),
          method: model.method,
          nonNegative: model.nonNegative,
          options: { ...(model.options ?? DEFAULT_OPTIONS) },
          includeReport: true,
        },
      };
    }

    async function solve() {
      readFields();
      const built = request();
      if (built.error) return note("sheet-solver-status", MESSAGES[built.error]);
      note("sheet-solver-status", "계산 중…");
      $("btn-sheet-solver-ok").disabled = true;
      $("btn-sheet-solver-stop").hidden = false;
      // 요청 때의 시트에만 쓴다. 계산하는 동안 대화상자가 닫히거나 시트가 바뀌면 답을 버린다(`null`).
      const sheet = getActiveSheetName();
      let answer;
      try {
        answer = await engine.run(built.body, { dialogId: "sheet-solver-dialog" });
      } catch (err) {
        return finish(String(err.message || err));
      } finally {
        job = null;
      }
      if (answer === null) return finish(OUTCOMES.cancelled);
      finish("");
      saveModel(sheet, model);
      if (!["optimal", "converged", "limit"].includes(answer.status)) return note("sheet-solver-status", OUTCOMES[answer.status] ?? "");
      pending = { sheet, cells: answer.cells, values: answer.values, report: answer.report ?? null };
      $("sheet-solver-result-text").textContent = OUTCOMES[answer.status];
      kit.setChecked("sheet-solver-keep", true);
      kit.setChecked("sheet-solver-restore", false);
      kit.setChecked("sheet-solver-rep-answer", false);
      kit.setChecked("sheet-solver-rep-sensitivity", false);
      kit.setChecked("sheet-solver-rep-limits", false);
      kit.closeDialog("sheet-solver-dialog");
      kit.openDialog("sheet-solver-result-dialog");
      return true;
    }

    function finish(message) {
      $("btn-sheet-solver-ok").disabled = false;
      $("btn-sheet-solver-stop").hidden = true;
      note("sheet-solver-status", message);
      return false;
    }

    // ---- 보고서 (응답·민감도·한계) ----
    function reportEdits(kind, report) {
      const edits = [];
      const put = (r, c, v) => {
        const text = String(v ?? "");
        if (text !== "") edits.push({ ref: refsApi.refOf(r, c), value: text, formula: "" });
      };
      if (kind === "answer") {
        put(1, 2, "목표 셀");
        put(2, 2, "셀"); put(2, 3, "초기 값"); put(2, 4, "최종 값");
        put(3, 2, absolute(report.objectiveCell));
        put(3, 3, fmtNum(report.initialObjective));
        put(3, 4, fmtNum(report.finalObjective));
        let row = 5;
        put(row, 2, "변수 셀");
        row += 1;
        put(row, 2, "셀"); put(row, 3, "초기 값"); put(row, 4, "최종 값"); put(row, 5, "정수");
        for (const v of report.variables ?? []) {
          row += 1;
          put(row, 2, absolute(v.cell));
          put(row, 3, fmtNum(v.initial));
          put(row, 4, fmtNum(v.final));
          put(row, 5, v.integer ? "정수" : "연속");
        }
        row += 2;
        put(row, 2, "제한 조건");
        row += 1;
        put(row, 2, "셀"); put(row, 3, "셀 값"); put(row, 4, "수식"); put(row, 5, "상태"); put(row, 6, "여유분");
        for (const c of report.constraints ?? []) {
          row += 1;
          put(row, 2, absolute(c.cell));
          put(row, 3, fmtNum(c.value));
          put(row, 4, absolute(c.cell) + " " + c.rel + " " + fmtNum(c.rhs));
          put(row, 5, c.binding ? "바인딩" : "바인딩되지 않음");
          put(row, 6, fmtNum(c.slack));
        }
      } else if (kind === "sensitivity") {
        put(1, 2, "변수 셀");
        put(2, 2, "셀"); put(2, 3, "최종 값"); put(2, 4, "축소 비용"); put(2, 5, "목적 계수");
        let row = 2;
        for (const v of report.variables ?? []) {
          row += 1;
          put(row, 2, absolute(v.cell));
          put(row, 3, fmtNum(v.final));
          put(row, 4, fmtNum(v.reducedCost));
          put(row, 5, fmtNum(v.objCoef));
        }
        row += 2;
        put(row, 2, "제한 조건");
        row += 1;
        put(row, 2, "셀"); put(row, 3, "최종 값"); put(row, 4, "잠재 가격"); put(row, 5, "제한 조건 R.H. 변");
        for (const c of report.constraints ?? []) {
          row += 1;
          put(row, 2, absolute(c.cell));
          put(row, 3, fmtNum(c.value));
          put(row, 4, fmtNum(c.shadowPrice));
          put(row, 5, fmtNum(c.rhs));
        }
      } else if (kind === "limits") {
        put(1, 2, "목표");
        put(2, 2, "셀"); put(2, 3, "값");
        put(3, 2, absolute(report.objectiveCell));
        put(3, 3, fmtNum(report.finalObjective));
        put(5, 2, "변수");
        put(6, 2, "셀"); put(6, 3, "값"); put(6, 4, "하한"); put(6, 5, "목표 결과"); put(6, 6, "상한"); put(6, 7, "목표 결과");
        let row = 6;
        for (const v of report.variables ?? []) {
          row += 1;
          put(row, 2, absolute(v.cell));
          put(row, 3, fmtNum(v.final));
          put(row, 4, fmtNum(v.lowerLimit));
          put(row, 5, fmtNum(v.lowerObj));
          put(row, 6, fmtNum(v.upperLimit));
          put(row, 7, fmtNum(v.upperObj));
        }
      }
      return edits;
    }

    function nextReportName(tabs, prefix) {
      const existing = new Set([...(tabs.shownSheets?.() ?? []), ...(tabs.hiddenSheets?.() ?? [])].map((s) => names.fold(s)));
      for (let i = 1; i <= 999; i += 1) {
        const candidate = prefix + " " + i;
        if (!existing.has(names.fold(candidate))) return candidate;
      }
      return prefix + " " + Date.now();
    }

    async function writeReports(report, picked) {
      if (!report || picked.length === 0) return 0;
      const tabs = getTabs?.();
      if (!tabs) return 0;
      const labels = { answer: "응답 보고서", sensitivity: "민감도 보고서", limits: "한계 보고서" };
      let made = 0;
      for (const kind of picked) {
        const edits = reportEdits(kind, report);
        if (edits.length === 0) continue;
        const name = nextReportName(tabs, labels[kind]);
        if (!(await tabs.insert())) break;
        await tabs.rename(getActiveSheetName(), name);
        await applyCellEdits(edits, name);
        made += 1;
      }
      return made;
    }

    async function accept() {
      const answer = pending;
      pending = null;
      const keep = kit.checked("sheet-solver-keep");
      const picked = [
        kit.checked("sheet-solver-rep-answer") ? "answer" : null,
        kit.checked("sheet-solver-rep-sensitivity") ? "sensitivity" : null,
        kit.checked("sheet-solver-rep-limits") ? "limits" : null,
      ].filter(Boolean);
      kit.closeDialog("sheet-solver-result-dialog");
      if (!answer || answer.sheet !== getActiveSheetName()) return say("해 찾기: 원래 값을 유지했습니다");
      let done = true;
      if (keep) {
        const edits = answer.cells.flatMap((ref, i) => (
          Number.isFinite(answer.values?.[i]) ? [{ ref, value: String(answer.values[i]), formula: "" }] : []
        ));
        done = edits.length > 0 ? await applyCellEdits(edits, "해 찾기") : true;
      }
      const made = done ? await writeReports(answer.report, picked) : 0;
      if (!done) say(MESSAGES.protectedCell);
      else if (keep) say(made > 0 ? "해 찾기: 해 보존 · 보고서 " + made + "개" : "해 찾기: 해를 보존했습니다");
      else say(made > 0 ? "해 찾기: 원래 값 유지 · 보고서 " + made + "개" : "해 찾기: 원래 값을 유지했습니다");
      return done;
    }

    function bind() {
      $("btn-sheet-solver-ok")?.addEventListener("click", () => void solve());
      $("btn-sheet-solver-stop")?.addEventListener("click", () => job && void engine.cancel(job));
      $("btn-sheet-solver-options")?.addEventListener("click", () => openOptions());
      $("btn-sheet-solver-options-ok")?.addEventListener("click", () => applyOptions());
      $("btn-sheet-solver-c-add")?.addEventListener("click", () => editConstraint("add"));
      $("btn-sheet-solver-c-change")?.addEventListener("click", () => editConstraint("change"));
      $("btn-sheet-solver-c-delete")?.addEventListener("click", () => editConstraint("delete"));
      $("btn-sheet-solver-result-ok")?.addEventListener("click", () => void accept());
      $("sheet-solver-result-dialog")?.addEventListener("close", () => {
        pending = null;
      });
      return true;
    }

    return { open, openOptions, OUTCOMES, actions: { solver: () => Promise.resolve(open()) } };
  }

  host.__EASYOFFICE_SHEET_SOLVER_UI__ = { RELATIONS, METHODS, OUTCOMES, MAX_CONSTRAINTS, DEFAULT_OPTIONS };
  host.__EASYOFFICE_CREATE_SHEET_SOLVER_UI__ = createSheetSolverUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
