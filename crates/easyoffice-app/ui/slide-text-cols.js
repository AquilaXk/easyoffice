(function (host) {
  "use strict";

  // 홈 > 단락 > 열 추가 또는 제거 (한 열, 두 열, 세 열, 기타 열…) of the slide editor (PD-465). It sets `textCols` (the number of
  // columns and the gap between them) of the selected text boxes and shapes, PPTX `a:bodyPr` `numCol` and `spcCol`, drawn by
  // `slide-fx.js` as a multi-column block. 기타 열… is the dialog 열 with 숫자 and 간격; the gap is in centimetres like the other slide
  // dialogs. One menu choice or one dialog OK is one undo step for every object selected.
  // Reuse (구현 원칙 3단계): (1) no library; (2) the selection, the element update and the undo step are the canvas's, the menu items
  // and `run(act)` are the slide tools', the dialog is the shell's dialog kit; (3) nothing else is new.
  const TEXT_KINDS = new Set(["textbox", "shape"]);
  const PREFIX = "text-cols:";
  const QUICK = Object.freeze({ one: 1, two: 2, three: 3 });
  const DIALOG = "slide-cols-dialog";
  // The gap a column count gets when the box has none yet: half an inch, in hundredths of a point.
  const DEFAULT_SPACING_CPT = 3600;
  const CPT_PER_CM = 7200 / 2.54;
  const MSG_SELECT = "텍스트 상자나 도형을 먼저 선택하세요";

  const toCm = (cpt) => Math.round((cpt / CPT_PER_CM) * 100) / 100;

  function createSlideTextCols(deps, canvas) {
    const { document, pushUndoSnapshot } = deps;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const { MAX_TEXT_COLUMNS, MAX_COLUMN_SPACING_CPT } = host.__EASYOFFICE_SLIDE_FX__;
    const say = (msg) => {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    const selected = () => {
      const ids = canvas.getSelectedIds();
      return canvas.getElements().filter((e) => ids.includes(e.id) && TEXT_KINDS.has(e.kind));
    };

    // The menu radio items follow the first selected object: one column when it has none.
    function syncMenu() {
      const count = selected()[0]?.textCols?.count ?? 1;
      document.querySelectorAll(`[data-slide-act^="${PREFIX}"]`).forEach((item) => {
        const quick = QUICK[item.dataset.slideAct.slice(PREFIX.length)];
        item.setAttribute("aria-checked", quick === count ? "true" : "false");
      });
    }

    // `count` of 1 takes the columns off; the gap is the object's own, else the default.
    function apply(count, spacingCpt) {
      const els = selected();
      if (els.length === 0) return say(MSG_SELECT);
      pushUndoSnapshot(false);
      for (const el of els) {
        const patch = count === 1 ? null : { count, spacingCpt: spacingCpt ?? el.textCols?.spacingCpt ?? DEFAULT_SPACING_CPT };
        canvas.updateElement(el.id, { textCols: patch }, { recordUndo: false });
      }
      syncMenu();
      return true;
    }

    const maxSpacingCm = Math.floor((MAX_COLUMN_SPACING_CPT / CPT_PER_CM) * 100) / 100;

    function openDialog() {
      const first = selected()[0];
      if (!first) return say(MSG_SELECT);
      kit.setVal("slide-cols-number", String(first.textCols?.count ?? 1));
      kit.setVal("slide-cols-spacing", String(Math.min(maxSpacingCm, toCm(first.textCols?.spacingCpt ?? DEFAULT_SPACING_CPT))));
      kit.note("slide-cols-status", "");
      kit.openDialog(DIALOG);
      document.getElementById("slide-cols-number")?.focus?.();
      return true;
    }

    function confirmDialog() {
      const rawCount = String(kit.val("slide-cols-number") ?? "").trim();
      const rawGap = String(kit.val("slide-cols-spacing") ?? "").trim();
      const count = rawCount === "" ? NaN : Number(rawCount);
      const cm = rawGap === "" ? NaN : Number(rawGap);
      if (!Number.isInteger(count) || count < 1 || count > MAX_TEXT_COLUMNS) return kit.note("slide-cols-status", `열 수는 1~${MAX_TEXT_COLUMNS}의 정수여야 합니다`);
      const spacing = Math.round(cm * CPT_PER_CM);
      if (!Number.isFinite(cm) || cm < 0 || cm > maxSpacingCm || spacing < 0 || spacing > MAX_COLUMN_SPACING_CPT) return kit.note("slide-cols-status", `간격은 0~${maxSpacingCm}cm여야 합니다`);
      kit.closeDialog(DIALOG);
      return apply(count, spacing);
    }

    function bind() {
      document.getElementById("btn-slide-cols-ok")?.addEventListener("click", confirmDialog);
      document.getElementById(DIALOG)?.querySelectorAll?.("[data-dialog-close]").forEach((b) => b.addEventListener("click", () => kit.closeDialog(DIALOG)));
      syncMenu();
    }

    // A name outside the list changes nothing.
    function run(act) {
      if (typeof act !== "string" || !act.startsWith(PREFIX)) return false;
      const name = act.slice(PREFIX.length);
      if (name === "more") openDialog();
      else if (Object.hasOwn(QUICK, name)) apply(QUICK[name]);
      return true;
    }

    return { run, bind, closeAll: () => kit.closeDialog(DIALOG), onRender: syncMenu };
  }

  host.__EASYOFFICE_CREATE_SLIDE_TEXT_COLS__ = createSlideTextCols;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
