(function (host) {
  "use strict";

  // 수식 > 수식 분석 > 수식 계산 (PD-454): the dialog of the formula of the selected cell. 계산 replaces the underlined part by its
  // value, 한 단계씩 실행 opens the formula of a cell the underlined reference names and 나가기 gives back to the reference what
  // that formula comes to. The steps are the model of `sheet-formula-steps.js`; the engine calculates each part in a scratch
  // cell of a copy of the sheet, so the cells of the sheet are not touched and nothing is saved or undone.

  // A cell far from the data holds the part being calculated, in the copy the engine is sent.
  const SCRATCH = "XFD1000000";
  const MESSAGES = {
    noFormula: "수식이 있는 셀을 선택",
    long: "수식이 너무 길어 단계별로 계산할 수 없음",
    deep: "수식 중첩이 너무 깊어 단계별로 계산할 수 없음",
    unsupported: "이 수식은 단계별로 계산할 수 없음",
    engine: "계산하지 못했습니다",
    limit: "계산 단계가 너무 많음",
  };

  function createSheetFormulaEvalUi(deps) {
    const { document, kit, say, sheetDataStore, getActiveSheetName, getSelection, commitIfEditing, snapshotDomSheetCells, sheetStoreHelpers, grid } = deps;
    const stepsApi = host.__EASYOFFICE_SHEET_FORMULA_STEPS__;
    const $ = (id) => document.getElementById(id);
    let evaluation = null;
    let bound = false;
    let busy = false;

    const fold = (name) => String(name).toLowerCase();
    const sheetKey = (name) => Object.keys(sheetDataStore).find((key) => fold(key) === fold(name)) ?? null;
    const mapOf = (key) => (key === getActiveSheetName() ? snapshotDomSheetCells() : sheetDataStore[key] || {});
    const formulaOf = (map, ref) => String(map[ref]?.formula ?? "").replace(/^=/, "");

    async function evaluate(text, sheet) {
      const key = sheetKey(sheet);
      if (!key) return null;
      const copy = { ...mapOf(key), [SCRATCH]: { value: "", formula: "=" + text } };
      const live = await sheetStoreHelpers.evaluateLiveFormulaTargets({ ...sheetDataStore, [key]: copy }, key);
      const at = live ? live.formulaTargets.findIndex((target) => target.sheet === key && target.cell === SCRATCH) : -1;
      if (at < 0) return null;
      const raw = sheetStoreHelpers.extractEvaluatedTargetValue(live.rpcRes, live.targetValues, live.batchValues, live.formulaTargets[at], at, live.formulaTargets.length);
      return raw === undefined || raw === null ? null : String(raw);
    }

    const cellFormula = (sheet, ref) => {
      const key = sheetKey(sheet);
      return key ? formulaOf(mapOf(key), ref) : "";
    };

    function render() {
      if (!evaluation) return;
      const view = evaluation.view();
      $("sheet-evalformula-ref").textContent = view.reference;
      const box = $("sheet-evalformula-box");
      const underlined = document.createElement("u");
      underlined.textContent = view.mark;
      box.replaceChildren(document.createTextNode(view.before), underlined, document.createTextNode(view.after));
      $("btn-sheet-evalformula-step").textContent = view.finished ? "다시 시작" : "계산";
      $("btn-sheet-evalformula-in").disabled = busy || !view.canStepIn;
      $("btn-sheet-evalformula-out").disabled = busy || !view.nested;
      $("btn-sheet-evalformula-step").disabled = busy;
    }

    // Runs one request of a button; a refusal of the engine or of a limit is shown under the formula.
    async function request(work) {
      if (busy || !evaluation) return false;
      busy = true;
      render();
      kit.note("sheet-evalformula-status", "");
      let answer = null;
      try {
        answer = await work();
      } finally {
        busy = false;
      }
      if (answer?.limit) kit.note("sheet-evalformula-status", MESSAGES.limit);
      else if (answer?.failed) kit.note("sheet-evalformula-status", MESSAGES.engine);
      else if (answer?.error) kit.note("sheet-evalformula-status", MESSAGES[answer.error] ?? "");
      render();
      return Boolean(answer?.ok);
    }

    function restart() {
      const answer = evaluation.start();
      if (answer.error) kit.note("sheet-evalformula-status", MESSAGES[answer.error]);
      render();
    }

    function bind() {
      $("btn-sheet-evalformula-step")?.addEventListener("click", () => {
        if (evaluation.view().finished) restart();
        else void request(() => evaluation.evaluateNext());
      });
      $("btn-sheet-evalformula-in")?.addEventListener("click", () => void request(async () => evaluation.stepIn()));
      $("btn-sheet-evalformula-out")?.addEventListener("click", () => void request(() => evaluation.stepOut()));
      $("sheet-evalformula-dialog")?.addEventListener("close", () => {
        evaluation = null;
      });
      return true;
    }

    function open() {
      commitIfEditing();
      const sel = getSelection();
      const ref = grid.refOf(sel.ar, sel.ac);
      const sheet = getActiveSheetName();
      const formula = formulaOf(snapshotDomSheetCells(), ref);
      if (!formula) {
        say(MESSAGES.noFormula);
        return false;
      }
      bound ||= bind();
      const next = stepsApi.createEvaluation({ formula, sheet, ref, evaluate, cellFormula });
      const started = next.start();
      if (started.error) {
        say(MESSAGES[started.error]);
        return false;
      }
      evaluation = next;
      kit.note("sheet-evalformula-status", "");
      render();
      kit.openDialog("sheet-evalformula-dialog");
      return true;
    }

    return { open, actions: { "formula-eval": () => Promise.resolve(open()) } };
  }

  host.__EASYOFFICE_CREATE_SHEET_FORMULA_EVAL_UI__ = createSheetFormulaEvalUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
