(function (host) {
  "use strict";

  // 삽입 ▸ 기호 ▸ 수식 (PD-470).
  // Reuses `doc-math-edit.js` (`openFor`), `doc-math-convert.js` (`ommlToLatex`, `withinBounds`),
  // `doc-word-math.js` (`toMathML`), and `sheet-shape-ui.js` (`insertShape`, floating `textBox` shape with `mathOmml`).
  const MSG_NO_TOOL = "수식 입력 도구를 불러오지 못했습니다.";
  const MSG_NO_EDIT = "이 수식은 편집할 수 없습니다.";
  const BOX_W = 240;
  const BOX_H = 64;

  function createSheetEquationUi(deps) {
    const {
      document,
      getActiveSheetName,
      commitIfEditing,
      focusAnchor,
      enqueueWorkspaceHistoryOp,
      drainInFlightSheetWork,
      sheetHistory,
      say,
    } = deps;

    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    const objApi = () => host.__EASYOFFICE_SHEET_LAYOUT_OBJECTS__;
    const editor = () => host.__EASYOFFICE_DOC_MATH_EDIT__;
    const convert = () => host.__EASYOFFICE_DOC_MATH_CONVERT__;
    const shapeUi = () => host.__EASYOFFICE_SHEET_SHAPES__;

    function isProtected(sheet, notify) {
      const guard = host.__EASYOFFICE_SHEET_PROTECT__;
      if (!guard?.isOn(sheet)) return false;
      const p = layoutApi.protectOf(sheet);
      if (Array.isArray(p?.deny) && !p.deny.includes("objects")) return false;
      if (notify) {
        guard.alertBlocked?.();
        say("보호된 시트에서는 수식을 편집할 수 없습니다.");
      }
      return true;
    }

    async function insertEquationOmml(omml, plainText) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return { ok: false, error: "보호된 시트에서는 수식을 삽입할 수 없습니다." };
      let cleanOmml;
      try {
        cleanOmml = objApi().validateMathOmml(omml);
      } catch (err) {
        const msg = err?.message || "수식 형식이 올바르지 않습니다.";
        say(msg);
        return { ok: false, error: msg };
      }
      const shapes = shapeUi();
      if (!shapes?.insertShape) return { ok: false, error: MSG_NO_TOOL };
      const count = layoutApi.shapesOf(sheet).filter((s) => Boolean(s.mathOmml)).length + 1;
      return shapes.insertShape({
        kind: "textBox",
        name: "수식 " + count,
        text: String(plainText || ""),
        mathOmml: cleanOmml,
        fill: "none",
        stroke: "none",
        strokeWidthPt: 0,
        fontSizePt: 14,
        widthPx: BOX_W,
        heightPx: BOX_H,
      });
    }

    async function updateEquationOmml(shapeId, omml, plainText, targetSheet = null) {
      const sheet = targetSheet || getActiveSheetName();
      if (isProtected(sheet, true)) return false;
      let cleanOmml;
      try {
        cleanOmml = objApi().validateMathOmml(omml);
      } catch (err) {
        say(err?.message || "수식 형식이 올바르지 않습니다.");
        return false;
      }
      let updated = false;
      await enqueueWorkspaceHistoryOp(async () => {
        await drainInFlightSheetWork();
        commitIfEditing?.();
        const current = layoutApi.shapesOf(sheet);
        const idx = current.findIndex((s) => s.id === shapeId);
        if (idx < 0) return;
        const next = current.slice();
        next[idx] = {
          ...current[idx],
          mathOmml: cleanOmml,
          text: layoutApi.trimUtf8(String(plainText || ""), layoutApi.MAX_SHAPE_TEXT_BYTES),
        };
        const step = sheetHistory.begin({ parts: ["sheetLayout"] });
        layoutApi.setShapes(sheet, next);
        sheetHistory.commit(step);
        updated = true;
      });
      if (!updated) return false;
      say("수식 변경");
      focusAnchor?.();
      return true;
    }

    function insert() {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return false;
      const edit = editor();
      if (!edit?.openFor) {
        say(MSG_NO_TOOL);
        return false;
      }
      edit.openFor(document, "", (made) => {
        if (!made?.omml) return;
        void insertEquationOmml(made.omml, made.text);
      });
      return true;
    }

    function editShape(shapeId) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return false;
      const target = layoutApi.shapesOf(sheet).find((s) => s.id === shapeId);
      if (!target?.mathOmml) return false;
      const edit = editor();
      if (!edit?.openFor) {
        say(MSG_NO_TOOL);
        return false;
      }
      const latex = convert()?.ommlToLatex?.(target.mathOmml);
      if (latex === null || latex === undefined) {
        say(MSG_NO_EDIT);
        return false;
      }
      edit.openFor(document, latex, (made) => {
        if (!made?.omml) return;
        void updateEquationOmml(shapeId, made.omml, made.text, sheet);
      });
      return true;
    }

    const actions = {
      "insert-equation": () => Promise.resolve(insert()),
    };

    const api = { actions, insert, editShape, insertEquationOmml, updateEquationOmml };
    host.__EASYOFFICE_SHEET_EQUATION__ = api;
    return api;
  }

  host.__EASYOFFICE_CREATE_SHEET_EQUATION_UI__ = createSheetEquationUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
