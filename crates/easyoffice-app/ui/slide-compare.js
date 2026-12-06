// 검토 ▸ 비교 ▸ 비교·결합 (PD-467): compares the current presentation deck with another
// `.pptx`/`.ppsx`/`.odp` file decoded by the Rust engine (`convert_document_format` `decode`),
// lists slide-level changes, and merges user-selected additions, updates, or removals in one undo step.

(function (host) {
  "use strict";

  const DIALOG = "slide-compare-dialog";
  const MAX_COMPARE_FILE_BYTES = 10 * 1024 * 1024;
  const MAX_COMPARE_SLIDES = 512;
  const KIND_BADGE = Object.freeze({ added: "추가", removed: "삭제", modified: "변경", unchanged: "동일" });

  function slideTextOf(slide) {
    const title = String(slide?.title ?? "").trim();
    const lower = String(slide?.lower ?? "").trim();
    const notes = String(slide?.notes ?? "").trim();
    const elements = Array.isArray(slide?.elements) ? slide.elements : [];
    const elSummary = elements.map((el) => [el.kind || "", String(el.text || "").trim(), Math.round(el.x || 0), Math.round(el.y || 0)].join(":")).join("|");
    return { title, lower, notes, layout: String(slide?.layout || "titleAndContent"), transition: String(slide?.transition || "none"), elCount: elements.length, elSummary };
  }

  function slideLabel(slide, idx) {
    const t = String(slide?.title ?? "").trim();
    return (idx + 1) + "번 슬라이드" + (t ? ": " + t.slice(0, 48) : "");
  }

  function describeDiff(cur, tgt) {
    const parts = [];
    if (cur.title !== tgt.title) parts.push("제목");
    if (cur.lower !== tgt.lower) parts.push("본문");
    if (cur.notes !== tgt.notes) parts.push("메모");
    if (cur.layout !== tgt.layout) parts.push("레이아웃");
    if (cur.transition !== tgt.transition) parts.push("전환");
    if (cur.elCount !== tgt.elCount || cur.elSummary !== tgt.elSummary) parts.push("개체(" + cur.elCount + "/" + tgt.elCount + ")");
    return parts;
  }

  function diffDecks(currentDeck, targetDeck) {
    const curList = Array.isArray(currentDeck) ? currentDeck.slice(0, MAX_COMPARE_SLIDES) : [];
    const tgtList = Array.isArray(targetDeck) ? targetDeck.slice(0, MAX_COMPARE_SLIDES) : [];
    const maxLen = Math.max(curList.length, tgtList.length);
    const entries = [];
    const counts = { added: 0, removed: 0, modified: 0, unchanged: 0 };

    for (let i = 0; i < maxLen; i += 1) {
      const hasCur = i < curList.length;
      const hasTgt = i < tgtList.length;
      if (hasCur && hasTgt) {
        const curInfo = slideTextOf(curList[i]);
        const tgtInfo = slideTextOf(tgtList[i]);
        const changedFields = describeDiff(curInfo, tgtInfo);
        const kind = changedFields.length > 0 ? "modified" : "unchanged";
        counts[kind] += 1;
        entries.push({
          kind,
          currentIndex: i,
          targetIndex: i,
          label: slideLabel(tgtList[i], i),
          details: changedFields.length > 0 ? changedFields.join(", ") + " 변경" : "변경 없음",
          targetSlide: tgtList[i],
        });
      } else if (hasTgt) {
        counts.added += 1;
        entries.push({
          kind: "added",
          currentIndex: -1,
          targetIndex: i,
          label: slideLabel(tgtList[i], i),
          details: "새 슬라이드",
          targetSlide: tgtList[i],
        });
      } else {
        counts.removed += 1;
        entries.push({
          kind: "removed",
          currentIndex: i,
          targetIndex: -1,
          label: slideLabel(curList[i], i),
          details: "비교 파일에 없음",
          targetSlide: null,
        });
      }
    }
    return { entries, counts };
  }

  function mergeSelectedEntries(currentDeck, entries, selectedIndices) {
    const next = Array.isArray(currentDeck) ? structuredClone(currentDeck) : [];
    const toRemove = [];
    const toAdd = [];
    for (let idx = 0; idx < entries.length; idx += 1) {
      if (!selectedIndices.has(idx)) continue;
      const entry = entries[idx];
      if (entry.kind === "modified" && entry.currentIndex >= 0 && entry.currentIndex < next.length && entry.targetSlide) {
        next[entry.currentIndex] = structuredClone(entry.targetSlide);
      } else if (entry.kind === "removed" && entry.currentIndex >= 0 && entry.currentIndex < next.length) {
        toRemove.push(entry.currentIndex);
      } else if (entry.kind === "added" && entry.targetSlide) {
        toAdd.push(structuredClone(entry.targetSlide));
      }
    }
    // Remove in descending index order; keep at least one slide if no additions remain.
    toRemove.sort((a, b) => b - a);
    for (const pos of toRemove) {
      if (next.length + toAdd.length <= 1) break;
      next.splice(pos, 1);
    }
    for (const slide of toAdd) {
      if (next.length >= MAX_COMPARE_SLIDES) break;
      next.push(slide);
    }
    return next;
  }

  function createSlideCompare(deps) {
    const {
      document, invokeIpc, createEmptySlideStyleFields, slideDeckState: deck,
      getActiveSlideIndex, getPanels, pushUndoSnapshot, noteActivity,
    } = deps;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const $ = (id) => document.getElementById(id);
    const say = (msg) => { const fb = $("status-command-feedback"); if (fb) fb.textContent = msg; };

    let lastDiff = null;
    let selectedIndices = new Set();
    let requestSeq = 0;

    function syncMergeButton() {
      const btn = $("btn-slide-compare-merge");
      if (!btn) return;
      const enabled = Boolean(lastDiff && selectedIndices.size > 0);
      btn.disabled = !enabled;
      btn.classList?.toggle?.("dialog-btn-primary", enabled);
    }

    function renderList() {
      const list = $("slide-compare-list");
      if (!list) return;
      list.replaceChildren();
      if (!lastDiff) { syncMergeButton(); return; }
      const onlyChanges = Boolean($("slide-compare-only-changes")?.checked);
      let shown = 0;
      lastDiff.entries.forEach((entry, idx) => {
        if (onlyChanges && entry.kind === "unchanged") return;
        const row = document.createElement("div");
        row.className = "doc-compare-line doc-compare-" + (entry.kind === "modified" ? "added" : entry.kind);
        row.dataset.diffKind = entry.kind;
        if (entry.kind !== "unchanged") {
          const label = document.createElement("label");
          label.className = "dialog-checkbox";
          const cb = document.createElement("input");
          cb.type = "checkbox";
          cb.checked = selectedIndices.has(idx);
          cb.dataset.slideMergeIdx = String(idx);
          cb.addEventListener("change", () => {
            if (cb.checked) selectedIndices.add(idx);
            else selectedIndices.delete(idx);
            syncMergeButton();
          });
          const text = document.createElement("span");
          text.textContent = "[" + KIND_BADGE[entry.kind] + "] " + entry.label + " — " + entry.details;
          label.appendChild(cb);
          label.appendChild(text);
          row.appendChild(label);
        } else {
          row.textContent = "[" + KIND_BADGE.unchanged + "] " + entry.label;
        }
        list.appendChild(row);
        shown += 1;
      });
      if (shown === 0) {
        const empty = document.createElement("div");
        empty.className = "doc-compare-line doc-compare-unchanged";
        empty.textContent = onlyChanges ? "변경된 슬라이드가 없습니다." : "비교할 슬라이드가 없습니다.";
        list.appendChild(empty);
      }
      syncMergeButton();
    }

    async function compareBytes(fileName, bytes) {
      const seq = (requestSeq += 1);
      const nameEl = $("slide-compare-filename");
      const summaryEl = $("slide-compare-summary");
      const statusEl = $("slide-compare-status");
      if (nameEl) nameEl.textContent = fileName || "선택 안 함";
      if (summaryEl) summaryEl.textContent = "";
      if (statusEl) statusEl.textContent = "";
      lastDiff = null;
      selectedIndices = new Set();
      renderList();

      const size = Number(bytes?.byteLength ?? bytes?.length ?? 0);
      if (size === 0) {
        if (statusEl) statusEl.textContent = "빈 파일은 비교할 수 없습니다.";
        return null;
      }
      if (size > MAX_COMPARE_FILE_BYTES) {
        if (statusEl) statusEl.textContent = "비교 파일 크기 한도(10 MiB)를 초과했습니다.";
        return null;
      }
      if (typeof invokeIpc !== "function") {
        if (statusEl) statusEl.textContent = "비교 기능을 사용할 수 없습니다.";
        return null;
      }
      const u8 = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
      try {
        const sourceBase64 = host.__EASYOFFICE_SHEET_UTILS__.bytesToBase64(u8);
        const req = { action: "decode", fileName: String(fileName || "compare.pptx"), sourceBase64 };
        const pwdApi = host.__EASYOFFICE_OFFICE_PASSWORD__;
        const dec = pwdApi?.decodeWithPassword
          ? await pwdApi.decodeWithPassword(document, invokeIpc, req)
          : { res: await invokeIpc("convert_document_format", JSON.stringify(req)) };
        if (seq !== requestSeq) return null;
        const res = dec?.res;
        if (res?.status === "CANCELLED") {
          if (statusEl) statusEl.textContent = "비교를 취소했습니다.";
          return null;
        }
        if (res?.status !== "OK" || res.module !== "SLIDE" || !Array.isArray(res.slides)) {
          if (statusEl) statusEl.textContent = "프레젠테이션 파일(.pptx·.ppsx·.odp)만 비교할 수 있습니다.";
          return null;
        }
        if (res.slides.length > MAX_COMPARE_SLIDES) {
          if (statusEl) statusEl.textContent = "슬라이드 수 한도(512장)를 초과했습니다.";
          return null;
        }
        const codec = host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
        const targetDeck = codec?.hydrateDecodedDeck
          ? codec.hydrateDecodedDeck(res, createEmptySlideStyleFields || (() => ({})))
          : res.slides;
        const diff = diffDecks(deck, targetDeck);
        lastDiff = diff;
        diff.entries.forEach((entry, idx) => {
          if (entry.kind !== "unchanged") selectedIndices.add(idx);
        });
        if (summaryEl) {
          const c = diff.counts;
          summaryEl.textContent = `추가 ${c.added} · 변경 ${c.modified} · 삭제 ${c.removed} · 동일 ${c.unchanged}`;
        }
        renderList();
        return diff;
      } catch (err) {
        if (seq !== requestSeq) return null;
        if (statusEl) statusEl.textContent = err?.message || String(err);
        return null;
      }
    }

    function applyMerge() {
      if (!lastDiff || selectedIndices.size === 0) return;
      let added = 0, modified = 0, removed = 0;
      for (const idx of selectedIndices) {
        const kind = lastDiff.entries[idx]?.kind;
        if (kind === "added") added += 1;
        else if (kind === "modified") modified += 1;
        else if (kind === "removed") removed += 1;
      }
      const merged = mergeSelectedEntries(deck, lastDiff.entries, selectedIndices);
      pushUndoSnapshot(false);
      deck.splice(0, deck.length, ...merged);
      const nextIdx = Math.max(0, Math.min(getActiveSlideIndex(), deck.length - 1));
      getPanels()?.renderSlideDeck?.(nextIdx);
      noteActivity?.();
      lastDiff = null;
      selectedIndices = new Set();
      syncMergeButton();
      kit.closeDialog(DIALOG);
      say(`슬라이드 결합 완료 (추가 ${added} · 변경 ${modified} · 삭제 ${removed})`);
    }

    function open() {
      const statusEl = $("slide-compare-status");
      if (statusEl) statusEl.textContent = "";
      syncMergeButton();
      kit.openDialog(DIALOG);
      $("btn-slide-compare-pick")?.focus?.();
    }

    function run(act) {
      if (act !== "slide-compare") return false;
      open();
      return true;
    }

    function bind() {
      const dlg = $(DIALOG);
      let fileInput = $("slide-compare-file");
      if (!fileInput && dlg) {
        fileInput = document.createElement("input");
        fileInput.id = "slide-compare-file";
        fileInput.type = "file";
        fileInput.hidden = true;
        fileInput.setAttribute("accept", ".pptx,.ppsx,.odp");
        fileInput.setAttribute("aria-label", "비교할 프레젠테이션 파일 선택");
        dlg.appendChild(fileInput);
      }
      $("btn-slide-compare-pick")?.addEventListener("click", () => {
        if (fileInput) { fileInput.value = ""; fileInput.click(); }
      });
      fileInput?.addEventListener("change", async () => {
        const file = fileInput.files?.[0];
        if (!file) return;
        const size = Number(file.size ?? 0);
        if (size > MAX_COMPARE_FILE_BYTES) {
          await compareBytes(file.name, { byteLength: size });
          return;
        }
        try {
          await compareBytes(file.name, new Uint8Array(await file.arrayBuffer()));
        } catch (err) {
          const statusEl = $("slide-compare-status");
          if (statusEl) statusEl.textContent = err?.message || String(err);
        }
      });
      $("slide-compare-only-changes")?.addEventListener("change", renderList);
      $("btn-slide-compare-merge")?.addEventListener("click", applyMerge);
      $(DIALOG)?.querySelectorAll?.("[data-dialog-close]").forEach((btn) => btn.addEventListener("click", () => kit.closeDialog(DIALOG)));
    }

    const api = { bind, run, compareBytes, diffDecks, mergeSelectedEntries, closeAll: () => kit.closeDialog(DIALOG) };
    host.__EASYOFFICE_SLIDE_COMPARE__ = api;
    return api;
  }

  host.__EASYOFFICE_CREATE_SLIDE_COMPARE__ = createSlideCompare;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
