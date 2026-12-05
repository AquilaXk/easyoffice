(function (host) {
  "use strict";

  // 가상 분석·해 찾기·빠른 채우기가 엔진에 묻는 길 (PD-464). 계산은 모두 엔진의 `whatIf` 명령이 하고, 이 모듈은 요청을 보내고
  // 실패를 말로 바꾼다. 세션이 요청 전에 지금 시트 값(편집 중인 셀 포함)을 받는다.
  const FAILURES = {
    limit: "통합 문서가 엔진 세션 한도를 넘어 계산할 수 없습니다",
    structure: "계산하지 못했습니다",
    protected: "보호된 시트입니다",
    error: "계산하지 못했습니다",
  };

  function createWhatIfEngine(deps) {
    const { sheetDataStore, getActiveSheetName, snapshotDomSheetCells, sheetStoreHelpers } = deps;

    // `request`는 `op`와 그 인수. 답을 돌려주고, 실패하면 화면에 보일 문구로 `Error`를 던진다.
    async function run(request) {
      const sheet = getActiveSheetName();
      const map = { ...sheetDataStore, [sheet]: snapshotDomSheetCells() };
      const result = await sheetStoreHelpers.runWhatIf(map, { ...request, sheet });
      if (result.ok) return result.answer;
      throw new Error(result.message || FAILURES[result.reason] || FAILURES.error);
    }

    // 세션 없이 되는 요청(빠른 채우기)과 해 찾기 취소는 세션 순서를 기다리지 않는다.
    const direct = (request) => sheetStoreHelpers.callSheetAction({ sessionAction: "whatIf", ...request });
    const cancel = (job) => direct({ op: "cancel", job });

    return { run, direct, cancel };
  }

  host.__EASYOFFICE_CREATE_SHEET_WHATIF_ENGINE__ = createWhatIfEngine;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
