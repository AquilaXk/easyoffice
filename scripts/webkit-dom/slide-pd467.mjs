import assert from "node:assert/strict";

// PD-467 in real WebKit + real Rust backend: Quick Styles renders valid CSS drop-shadow/gradient,
// Theme Gallery applies Ion cleanly without inverting shadows, and Slide Compare decodes real
// Rust-encoded PPTX/ODP bytes, merges with 1-step undo, and rejects corrupt bytes fail-closed.

const act = (page, name) => page.evaluate((a) => window.__EASYOFFICE_SLIDE_RUN_ACT__(a), name);

export const slidePd467Steps = [
  ["PD-467: 빠른 스타일 renders real drop-shadow & gradient, 테마 갤러리 applies 이온 cleanly, and PPTX/ODP round-trip via Rust engine", async (page) => {
    const id = await page.evaluate(() => {
      const c = window.__EASYOFFICE_SLIDE_CANVAS__;
      const el = c.addElement({ kind: "shape", shapeType: "rect", x: 100, y: 100, w: 220, h: 100, text: "스타일" });
      c.setSelectedIds([el.id]);
      return el.id;
    });

    await act(page, "quick-styles");
    await page.waitForSelector("#slide-quick-styles-dialog[open]");
    await page.selectOption("#slide-qs-category", "intense");
    await page.evaluate(() => {
      const sel = document.getElementById("slide-qs-preset");
      sel.value = sel.options[1].value;
      sel.dispatchEvent(new Event("change"));
    });
    await page.click("#btn-slide-qs-ok");

    const styled = await page.evaluate((elId) => {
      const card = document.querySelector(`#slide-canvas-layer [data-element-id="${elId}"]`);
      const cs = getComputedStyle(card);
      const el = window.__EASYOFFICE_SLIDE_CANVAS__.getElements().find((e) => e.id === elId);
      return { filter: cs.filter, bg: cs.backgroundImage, shadow: el.shadow };
    }, id);
    assert.match(styled.filter, /drop-shadow\(/, `computed drop-shadow filter rendered: ${styled.filter}`);
    assert.doesNotMatch(styled.filter, /NaN/);
    assert.match(styled.bg, /linear-gradient\(/, `computed gradient rendered: ${styled.bg}`);
    assert.deepEqual(styled.shadow, { color: "000000", alphaPct: 35, blurPt: 7, distPt: 4, angleDeg: 90 });

    // Theme Gallery defaults to EasyOffice and switches cleanly to Ion without inverting black shadow.
    await act(page, "theme-gallery");
    await page.waitForSelector("#slide-theme-dialog[open]");
    assert.equal(await page.inputValue("#slide-theme-preset"), "easyoffice");
    await page.selectOption("#slide-theme-preset", "ion");
    await page.click("#btn-slide-theme-ok");

    const themed = await page.evaluate((elId) => {
      const el = window.__EASYOFFICE_SLIDE_CANVAS__.getElements().find((e) => e.id === elId);
      const stageBg = getComputedStyle(document.getElementById("slide-stage-box")).backgroundImage;
      return { shadowColor: el.shadow?.color, scheme: window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide().colorScheme?.name, stageBg };
    }, id);
    assert.equal(themed.scheme, "이온");
    assert.equal(themed.shadowColor, "000000", "black drop shadow stays black on Ion theme");
    assert.match(themed.stageBg, /linear-gradient\(/);

    // Real Rust backend round-trip: encode deck to PPTX & ODP, then decode back.
    const rt = await page.evaluate(async (elId) => {
      const codec = window.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
      const deck = window.__EASYOFFICE_OFFICE_PRINT__.slideDeckState;
      const payload = codec.serializeDeckPayload(deck, document);
      const ipc = async (body) => {
        const res = await fetch("/api/ipc", {
          method: "POST",
          headers: { "Content-Type": "application/json", "X-EasyOffice-Ipc": "1" },
          body: JSON.stringify({ command: "convert_document_format", payload: JSON.stringify(body) }),
        });
        return await res.json();
      };
      const results = {};
      for (const targetFormat of ["pptx", "odp"]) {
        const enc = await ipc({ ...payload, sourceFormat: "pptx", targetFormat, title: "pd467-rt" });
        const dec = await ipc({ action: "decode", fileName: `pd467-rt.${targetFormat}`, sourceBase64: enc.convertedBase64 });
        const el = dec?.slides?.[0]?.elements?.find((e) => e.id === elId) || dec?.slides?.[0]?.elements?.[0];
        results[targetFormat] = {
          encStatus: enc?.status,
          decStatus: dec?.status,
          module: dec?.module,
          slideCount: dec?.slides?.length || 0,
          hasShadow: Boolean(el?.shadow),
          shadowBlur: el?.shadow?.blurPt ?? null,
          fillExtKind: el?.fillExt?.kind ?? null,
        };
      }
      return results;
    }, id);
    assert.equal(rt.pptx.encStatus, "OK", JSON.stringify(rt.pptx));
    assert.equal(rt.pptx.decStatus, "OK", JSON.stringify(rt.pptx));
    assert.equal(rt.pptx.module, "SLIDE");
    assert.equal(rt.pptx.hasShadow, true, "shadow survived real PPTX round-trip");
    assert.equal(rt.pptx.fillExtKind, "gradient", "gradient fillExt survived real PPTX round-trip");
    assert.equal(rt.odp.encStatus, "OK", JSON.stringify(rt.odp));
    assert.equal(rt.odp.decStatus, "OK", JSON.stringify(rt.odp));
    assert.equal(rt.odp.module, "SLIDE");
  }],

  ["PD-467: 비교·결합 has no stale empty placeholder, decodes real PPTX/ODP via Rust engine, preserves media & actions, merges with undo, and rejects corrupt bytes", async (page) => {
    // Seed a registered WAV clip on the current deck to verify compareBytes does not reset global clips.
    const origClipId = await page.evaluate(() => {
      const wav = new Uint8Array([0x52, 0x49, 0x46, 0x46, 0x0c, 0x00, 0x00, 0x00, 0x57, 0x41, 0x56, 0x45, 0x66, 0x6d, 0x74, 0x01]);
      const id = window.__EASYOFFICE_SLIDE_MEDIA__.register(wav, "wav");
      window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide().transitionSound = { name: "원본소리", mediaId: id };
      return id;
    });
    assert.ok(origClipId, "registered initial WAV clip");

    await act(page, "slide-compare");
    await page.waitForSelector("#slide-compare-dialog[open]");

    // Verify #slide-compare-list never shows the unrelated conditional-formatting "규칙 없음" placeholder.
    const beforeContent = await page.evaluate(() => getComputedStyle(document.getElementById("slide-compare-list"), "::before").content);
    assert.equal(beforeContent === "none" || beforeContent === "normal", true, `unexpected empty placeholder: ${beforeContent}`);

    // Encode a real 2-slide PPTX (with slide:1 actionClick on slide 2) via Rust backend and pass its real bytes into compareBytes().
    const cmpRes = await page.evaluate(async (clipId) => {
      const ipc = async (body) => {
        const res = await fetch("/api/ipc", {
          method: "POST",
          headers: { "Content-Type": "application/json", "X-EasyOffice-Ipc": "1" },
          body: JSON.stringify({ command: "convert_document_format", payload: JSON.stringify(body) }),
        });
        return await res.json();
      };
      const enc = await ipc({
        sourceFormat: "pptx",
        targetFormat: "pptx",
        title: "revised",
        slides: [
          { title: "수정된 첫 슬라이드", bullets: ["항목 A"], notes: "메모", layout: "titleAndContent", transition: "fade", aspect: "16:9", elements: [] },
          {
            title: "추가된 둘째 슬라이드", bullets: ["항목 B"], notes: "", layout: "titleAndContent", transition: "none", aspect: "16:9",
            elements: [{ id: "act-1", kind: "shape", shapeType: "rect", x: 60, y: 80, w: 160, h: 60, text: "처음으로", actionClick: "slide:1" }],
          },
        ],
      });
      const rawBytes = window.__EASYOFFICE_SHEET_UTILS__.base64ToBytes(enc.convertedBase64);
      const cmp = window.__EASYOFFICE_SLIDE_COMPARE__;
      const corrupt = await cmp.compareBytes("corrupt.pptx", new Uint8Array([0x50, 0x4b, 0x03, 0x04, 0, 0]));
      const corruptMsg = document.getElementById("slide-compare-status").textContent;
      const diff = await cmp.compareBytes("revised.pptx", rawBytes);
      return {
        corruptIsNull: corrupt === null,
        corruptMsg,
        counts: diff?.counts || null,
        mergeDisabled: document.getElementById("btn-slide-compare-merge").disabled,
        clipAliveAfterCompare: Boolean(window.__EASYOFFICE_SLIDE_MEDIA__.clipOf(clipId)),
        revisedBase64: enc.convertedBase64,
      };
    }, origClipId);
    assert.equal(cmpRes.corruptIsNull, true, "corrupt PPTX bytes rejected fail-closed");
    assert.ok(cmpRes.corruptMsg.length > 0, "corrupt PPTX displays error status");
    assert.equal(cmpRes.counts?.modified, 1, JSON.stringify(cmpRes.counts));
    assert.equal(cmpRes.counts?.added, 1, JSON.stringify(cmpRes.counts));
    assert.equal(cmpRes.mergeDisabled, false);
    assert.equal(cmpRes.clipAliveAfterCompare, true, "existing media clip stays alive during compareBytes");

    // Cancel after compare must leave existing deck & clips intact; then reopen and merge.
    await page.click("#slide-compare-dialog [data-dialog-close]");
    await page.waitForFunction(() => !document.getElementById("slide-compare-dialog").open);
    const afterCancel = await page.evaluate((clipId) => ({
      slides: window.__EASYOFFICE_OFFICE_PRINT__.slideDeckState.length,
      clipAlive: Boolean(window.__EASYOFFICE_SLIDE_MEDIA__.clipOf(clipId)),
    }), origClipId);
    assert.equal(afterCancel.slides, 1);
    assert.equal(afterCancel.clipAlive, true, "existing media clip stays alive after cancelling compare");

    await act(page, "slide-compare");
    await page.waitForSelector("#slide-compare-dialog[open]");
    const reDiff = await page.evaluate(async (b64) => {
      const rawBytes = window.__EASYOFFICE_SHEET_UTILS__.base64ToBytes(b64);
      const diff = await window.__EASYOFFICE_SLIDE_COMPARE__.compareBytes("revised.pptx", rawBytes);
      return diff?.counts || null;
    }, cmpRes.revisedBase64);
    assert.equal(reDiff?.modified, 1);
    assert.equal(reDiff?.added, 1);

    // Merge and verify 2 slides rendered with preserved actionClick, then undo back to 1 slide with intact clip.
    await page.click("#btn-slide-compare-merge");
    await page.waitForFunction(() => !document.getElementById("slide-compare-dialog").open);
    assert.equal(await page.locator("#slide-thumb-list .slide-thumb").count(), 2);
    const mergedState = await page.evaluate((clipId) => {
      const deck = window.__EASYOFFICE_OFFICE_PRINT__.slideDeckState;
      return {
        addedAction: deck[1]?.elements?.find((e) => e.actionClick)?.actionClick || null,
        clipAliveAfterMerge: Boolean(window.__EASYOFFICE_SLIDE_MEDIA__.clipOf(clipId)),
      };
    }, origClipId);
    assert.equal(mergedState.addedAction, "slide:1", "imported slide actionClick preserved after real PPTX merge");
    assert.equal(mergedState.clipAliveAfterMerge, true, "original media clip stays alive for undo");

    await page.evaluate(() => document.querySelector('[data-studio-menu-cmd="studio-undo"]').click());
    await page.waitForFunction(() => document.querySelectorAll("#slide-thumb-list .slide-thumb").length === 1);
    const restoredSound = await page.evaluate(() => {
      const s = window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide();
      return s.transitionSound?.mediaId ? Boolean(window.__EASYOFFICE_SLIDE_MEDIA__.clipOf(s.transitionSound.mediaId)) : false;
    });
    assert.equal(restoredSound, true, "undone slide transition sound clip still resolves");
  }],
];
