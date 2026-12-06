(function (host) {
  "use strict";

  const CALCULATING_LABEL = "계산";

  function isScrubbableLiteral(seg) {
    return seg.isLiteral && seg.text.trim().length > 0;
  }

  function assertValidScrubResponse(origText, res) {
    if (!res || typeof res.scrubbedText !== "string" || (origText.length > 0 && res.scrubbedText.length === 0)) {
      throw new Error("개인정보 마스킹 응답 검증에 실패했습니다.");
    }
  }

  function createSheetStoreScrub(deps) {
    const {
      invokeIpc,
      tokenizeFormulaStringLiterals,
      isFormulaStr,
      isInputEntry,
      cloneStore,
      sheetMapHasAnyFormula,
      computeEvaluatedSheetStore,
    } = deps;

    function collectEntryScrubJob(entry, plainEntries, formulaJobs) {
      if (!isInputEntry(entry)) return;
      const formula = entry.formula || "";
      if (!isFormulaStr(formula)) {
        if ((entry.value || "").trim()) plainEntries.push(entry);
        return;
      }
      const segments = tokenizeFormulaStringLiterals(formula);
      const literalSegs = segments.filter(isScrubbableLiteral);
      if (literalSegs.length > 0) formulaJobs.push({ entry, segments, literalSegs });
    }

    function collectScrubJobs(candidateSheets, plainEntries, formulaJobs) {
      for (const snap of Object.values(candidateSheets)) {
        for (const entry of Object.values(snap || {})) {
          if (entry) collectEntryScrubJob(entry, plainEntries, formulaJobs);
        }
      }
    }

    async function invokeScrubTexts(texts) {
      if (texts.length === 0) return [];
      if (texts.length <= 32) {
        return Promise.all(texts.map((text) => invokeIpc("scrub_pii", text)));
      }
      const out = [];
      for (let i = 0; i < texts.length; i += 1024) {
        const chunk = texts.slice(i, i + 1024);
        const resp = await invokeIpc("scrub_pii", JSON.stringify({ texts: chunk }));
        const items = resp && Array.isArray(resp.results) ? resp.results : null;
        if (!items || items.length !== chunk.length) {
          throw new Error("scrub_pii 배치 응답이 올바르지 않습니다.");
        }
        for (let j = 0; j < items.length; j += 1) out.push(items[j]);
      }
      return out;
    }

    async function scrubSheetStoreMap(baseSheets, activeSheetName, trackAsyncFn) {
      const candidateSheets = cloneStore(baseSheets);
      const plainEntries = [];
      const formulaJobs = [];
      collectScrubJobs(candidateSheets, plainEntries, formulaJobs);

      const literalInputs = [];
      formulaJobs.forEach((job) => {
        job.literalSegs.forEach((seg) => literalInputs.push(seg));
      });

      const allTexts = plainEntries.map((entry) => entry.value).concat(literalInputs.map((seg) => seg.text));
      const allResults = await invokeScrubTexts(allTexts);
      for (let i = 0; i < allTexts.length; i += 1) {
        assertValidScrubResponse(allTexts[i], allResults[i]);
      }
      const plainResults = allResults.slice(0, plainEntries.length);
      const literalResults = allResults.slice(plainEntries.length);

      let totalMasked = 0;
      plainResults.forEach((res, idx) => {
        const count = Number(res.totalMasked || 0);
        if (count > 0 && res.scrubbedText !== plainEntries[idx].value) {
          plainEntries[idx].value = res.scrubbedText;
        }
        totalMasked += count;
      });

      let litOffset = 0;
      formulaJobs.forEach((job) => {
        let changed = false;
        job.literalSegs.forEach((seg) => {
          const res = literalResults[litOffset];
          litOffset += 1;
          const count = Number(res.totalMasked || 0);
          if (count > 0 && res.scrubbedText !== seg.text) {
            seg.text = res.scrubbedText;
            changed = true;
          }
          totalMasked += count;
        });
        if (changed) {
          job.entry.formula = job.segments
            .map((seg) => (seg.isLiteral ? '"' + seg.text.replaceAll('"', '""') + '"' : seg.text))
            .join("");
          job.entry.value = "";
        }
      });

      if (totalMasked === 0) {
        return { nextSheets: baseSheets, totalMasked: 0 };
      }

      let nextSheets = candidateSheets;
      if (sheetMapHasAnyFormula(candidateSheets)) {
        const evalPromise = computeEvaluatedSheetStore(candidateSheets, activeSheetName, null);
        const evaluated = trackAsyncFn ? await trackAsyncFn(evalPromise) : await evalPromise;
        nextSheets = evaluated.sheets;
      }
      return { nextSheets, totalMasked };
    }

    const calcProgress = { pending: Infinity, stalled: 0 };
    function followCalculation(rpcRes, feedback) {
      if (rpcRes?.timedOut !== true) {
        calcProgress.pending = Infinity;
        calcProgress.stalled = 0;
        if (feedback && feedback.textContent === CALCULATING_LABEL) feedback.textContent = "";
        return false;
      }
      if (feedback) feedback.textContent = CALCULATING_LABEL;
      const pending = Number(rpcRes.pending);
      if (!Number.isFinite(pending)) return false;
      calcProgress.stalled = pending < calcProgress.pending ? 0 : calcProgress.stalled + 1;
      calcProgress.pending = pending;
      return calcProgress.stalled < 2;
    }

    return { scrubSheetStoreMap, followCalculation };
  }

  host.__EASYOFFICE_CREATE_SHEET_STORE_SCRUB__ = createSheetStoreScrub;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
