(function (host) {
  "use strict";

  // 가상 분석·해 찾기·빠른 채우기가 엔진에 묻는 길 (PD-464). 계산은 모두 엔진의 `whatIf` 명령이 하고, 이 모듈은 요청을 보내고
  // 실패를 말로 바꾼다. 세션이 요청 전에 지금 시트 값(편집 중인 셀 포함)을 받는다.
  //
  // 계산이 도는 동안 사람이 대화상자를 닫거나 시트를 고칠 수 있다. 그래서 요청마다 `job` 이름을 붙여 대화상자가 닫히면 엔진에
  // 취소를 보내고, 요청 전에 시트 이름과 시트 내용의 변경 번호를 잡아 두었다가 답이 왔을 때 하나라도 다르면 답을 버린다(`null`).
  const FAILURES = {
    limit: "통합 문서가 엔진 세션 한도를 넘어 계산할 수 없습니다",
    structure: "계산하지 못했습니다",
    protected: "보호된 시트입니다",
    error: "계산하지 못했습니다",
  };
  const FNV_OFFSET = 0x811c9dc5;
  const FNV_PRIME = 0x01000193;

  function fold(hash, text) {
    let h = hash;
    for (let i = 0; i < text.length; i += 1) h = Math.imul(h ^ text.charCodeAt(i), FNV_PRIME) >>> 0;
    return Math.imul(h ^ 0x1f, FNV_PRIME) >>> 0;
  }

  function createWhatIfEngine(deps) {
    const { document, sheetDataStore, getActiveSheetName, snapshotDomSheetCells, sheetStoreHelpers } = deps;
    let jobs = 0;

    // 시트 이름과 그 시트의 칸(값·수식)에서 센 변경 번호. 칸이 하나라도 바뀌거나 다른 시트로 가면 달라진다.
    function stamp() {
      const cells = snapshotDomSheetCells();
      let hash = FNV_OFFSET;
      let count = 0;
      for (const ref of Object.keys(cells)) {
        const entry = cells[ref];
        if (!entry || (!entry.value && !entry.formula)) continue;
        hash = fold(fold(fold(hash, ref), String(entry.value ?? "")), String(entry.formula ?? ""));
        count += 1;
      }
      return getActiveSheetName() + "|" + count + "|" + hash;
    }

    const direct = (request) => sheetStoreHelpers.callSheetAction({ sessionAction: "whatIf", ...request });
    const cancel = (job) => direct({ op: "cancel", job });
    const newJob = () => "wi-" + Date.now().toString(36) + "-" + (jobs += 1);

    // `request`는 `op`와 그 인수. 답을 돌려준다. 대화상자가 닫혔거나(엔진이 취소로 답함) 시트가 바뀌었으면 `null`.
    // 실패하면 화면에 보일 문구로 `Error`를 던진다. `dialogId`의 대화상자가 닫히면 취소를 보낸다.
    async function run(request, { dialogId = null } = {}) {
      const sheet = getActiveSheetName();
      const before = stamp();
      const job = request.job ?? newJob();
      const dialog = dialogId ? document.getElementById(dialogId) : null;
      // 닫힌 대화상자의 답은 엔진이 취소로 답했든 끝까지 계산해 답했든 버린다.
      let closed = false;
      const onClose = () => {
        closed = true;
        void Promise.resolve(cancel(job)).catch(() => {});
      };
      dialog?.addEventListener("close", onClose);
      try {
        const map = { ...sheetDataStore, [sheet]: snapshotDomSheetCells() };
        const result = await sheetStoreHelpers.runWhatIf(map, { ...request, job, sheet });
        if (!result.ok) throw new Error(result.message || FAILURES[result.reason] || FAILURES.error);
        const answer = result.answer;
        if (closed || answer?.cancelled === true || answer?.status === "cancelled") return null;
        return stamp() === before ? answer : null;
      } finally {
        dialog?.removeEventListener?.("close", onClose);
      }
    }

    return { run, direct, cancel, stamp, newJob };
  }

  host.__EASYOFFICE_CREATE_SHEET_WHATIF_ENGINE__ = createWhatIfEngine;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
