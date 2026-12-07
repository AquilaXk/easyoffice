import assert from "node:assert/strict";

// PD-408 in a real WebKit with real layout: a text set along a warp, the equation as MathML, a motion path and a trigger in the show,
// the outline view, the rehearsal and the handout pages. What is measured is where the browser put the boxes and glyphs.

const OMML = "<m:oMath><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>b</m:t></m:r></m:den></m:f></m:oMath>";
const act = (page, name) => page.evaluate((a) => window.__EASYOFFICE_SLIDE_RUN_ACT__(a), name);
const addBox = (page, spec) => page.evaluate((s) => window.__EASYOFFICE_SLIDE_CANVAS__.addElement({ kind: "textbox", x: 100, y: 100, w: 400, h: 120, text: "Warp", ...s })?.id, spec);
const rect = (page, selector) => page.evaluate((s) => {
  const r = document.querySelector(s)?.getBoundingClientRect();
  return r ? { left: r.left, top: r.top, width: r.width, height: r.height } : null;
}, selector);
const nextFrames = (page, n = 3) => page.evaluate(async (count) => { for (let i = 0; i < count; i += 1) await new Promise((r) => requestAnimationFrame(r)); }, n);

export const slideParitySteps = [
  ["WordArt sets the text along the curve of its warp: an arch rises in the middle, the glyphs are painted and the real text is hidden", async (page) => {
    await addBox(page, { text: "ABCDEFGHIJKLMNOPQRST", fontSizePt: 36, wordArt: { warp: { preset: "textArchUp", adj: {} }, outline: { color: "C00000", widthPt: 1 } } });
    await page.waitForSelector("#slide-canvas-layer .slide-warp textPath");
    const m = await page.evaluate(() => {
      const t = document.querySelector("#slide-canvas-layer .slide-warp text");
      const n = t.getNumberOfChars();
      return { n, first: t.getStartPositionOfChar(0).y, mid: t.getStartPositionOfChar(Math.floor(n / 2)).y, last: t.getStartPositionOfChar(n - 1).y, length: t.getComputedTextLength(), stroke: document.querySelector("#slide-canvas-layer .slide-warp").getAttribute("stroke"),
        hidden: getComputedStyle(document.querySelector("#slide-canvas-layer .slide-el-textbox")).color };
    });
    assert.equal(m.n, 20);
    assert.ok(m.length > 100, "the glyphs have a length along the curve");
    assert.ok(m.mid < m.first - 5 && m.mid < m.last - 5, `an arch: ${JSON.stringify(m)}`);
    assert.equal(m.stroke, "#C00000");
    assert.match(m.hidden, /rgba\(0, 0, 0, 0\)|transparent/, "the real text stays but is not painted");
    const svg = await rect(page, "#slide-canvas-layer .slide-warp");
    const card = await rect(page, "#slide-canvas-layer .slide-el");
    assert.ok(Math.abs(svg.width - card.width) < 4 && Math.abs(svg.height - card.height) < 4, `the drawing fills the box: ${JSON.stringify([svg, card])}`);
  }],

  ["WordArt without a warp paints the outline, the shadow, the glow and the reflection with the text", async (page) => {
    await addBox(page, { wordArt: { outline: { color: "112233", widthPt: 2 }, shadow: { color: "000000", alphaPct: 40, blurPt: 4, distPt: 3, angleDeg: 45 }, glow: { color: "FFC000", radiusPt: 8, alphaPct: 60 }, reflection: { alphaPct: 50, sizePct: 55, distPt: 0 } } });
    const style = await page.evaluate(() => {
      const s = getComputedStyle(document.querySelector("#slide-canvas-layer .slide-el-textbox"));
      return { stroke: s.webkitTextStrokeWidth, shadow: s.textShadow, reflect: getComputedStyle(document.querySelector("#slide-canvas-layer .slide-el")).webkitBoxReflect };
    });
    assert.ok(parseFloat(style.stroke) > 0, JSON.stringify(style));
    assert.ok(style.shadow.split("rgb").length >= 4, "a shadow and three glow layers: " + style.shadow);
    assert.ok(style.reflect && style.reflect !== "none", style.reflect);
  }],

  ["the 텍스트 효과 dialog changes the warp of the selected text box", async (page) => {
    await addBox(page, {});
    await act(page, "text-effects");
    await page.waitForSelector("#slide-wa-dialog[open]");
    await page.selectOption("#slide-wa-warp", "textWave1");
    await page.check("#slide-wa-glow");
    await page.click("#btn-slide-wa-ok");
    await page.waitForSelector("#slide-canvas-layer .slide-warp textPath");
    const art = await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.getElements()[0].wordArt);
    assert.equal(art.warp.preset, "textWave1");
    assert.equal(art.glow.color, "FFC000");
  }],

  ["the WordArt gallery inserts a styled text box", async (page) => {
    await act(page, "insert-wordart");
    await page.waitForSelector("#slide-wa-gallery[open] .slide-wa-style");
    assert.equal(await page.locator("#slide-wa-grid .slide-wa-style").count(), 15);
    await page.click("#slide-wa-grid .slide-wa-style:nth-child(6)");
    const el = await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.getElements()[0]);
    assert.equal(el.text, "여기에 텍스트 입력");
    assert.equal(el.wordArt.outline.color, "4472C4");
  }],

  ["an equation is drawn as MathML with a size of its own, and the equation dialog hands its result to the slide", async (page) => {
    await addBox(page, { text: "ab", math: { omml: OMML } });
    await page.waitForSelector("#slide-canvas-layer .slide-math math");
    const box = await rect(page, "#slide-canvas-layer .slide-math math");
    assert.ok(box.width > 5 && box.height > 10, JSON.stringify(box));
    assert.equal(await page.locator("#slide-canvas-layer .slide-math math mfrac").count(), 1);
    // The same dialog as the word processor's, with the sandboxed field frame, answers to the slide.
    await act(page, "insert-equation");
    await page.waitForSelector("#doc-math-dialog[open] #doc-math-host iframe");
    const frame = await (async () => {
      for (let i = 0; i < 100; i += 1) {
        const f = page.frames().find((x) => x.url().includes("math-editor.html"));
        if (f) return f;
        await new Promise((r) => setTimeout(r, 100));
      }
      return null;
    })();
    assert.ok(frame, "the field frame is loaded");
    await frame.waitForSelector("math-field");
    await frame.evaluate(() => { document.querySelector("math-field").value = "\\frac{x}{y}"; });
    await page.click("#btn-doc-math-ok");
    await page.waitForFunction(() => window.__EASYOFFICE_SLIDE_CANVAS__.getElements().filter((e) => e.math).length === 2);
    const made = await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.getElements().filter((e) => e.math).at(-1));
    assert.match(made.math.omml, /^<m:oMath>.*<m:f>/);
    assert.equal(await page.locator("#slide-canvas-layer .slide-math math").count(), 2);
  }],

  ["a motion path moves the object in the show and a trigger plays an effect on the click of another object", async (page) => {
    const a = await addBox(page, { x: 100, y: 100, w: 200, h: 80, text: "이동" });
    const b = await addBox(page, { x: 100, y: 300, w: 200, h: 80, text: "단추" });
    const c = await addBox(page, { x: 500, y: 300, w: 200, h: 80, text: "나타남" });
    await page.evaluate(([a1, b1, c1]) => {
      const slide = window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide();
      slide.anims = [
        { target: a1, class: "path", effect: "motionPath", start: "onClick", durationMs: 100, delayMs: 0, direction: "bottom", path: "M 0 0 L 0.25 0 E" },
        { target: c1, class: "entrance", effect: "appear", start: "onClick", durationMs: 100, delayMs: 0, direction: "bottom", trigger: b1 },
      ];
    }, [a, b, c]);
    await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.startPresenterShow());
    await page.waitForSelector("#slide-show-viewport .slide-el");
    const card = (id) => `#slide-show-viewport [data-element-id="${id}"]`;
    assert.equal(await page.evaluate((s) => getComputedStyle(document.querySelector(s)).visibility, card(c)), "hidden", "the triggered effect's object starts hidden");
    const x0 = (await rect(page, card(a))).left;
    await page.keyboard.press("Space");
    await page.waitForFunction(([s, x]) => document.querySelector(s).getBoundingClientRect().left > x + 20, [card(a), x0]);
    await page.waitForTimeout(500);
    const stage = await rect(page, "#slide-show-viewport .slide-canvas-layer--static");
    const moved = (await rect(page, card(a))).left - x0;
    assert.ok(Math.abs(moved - stage.width * 0.25) < stage.width * 0.02, `moved ${moved} of ${stage.width * 0.25}`);
    assert.equal(await page.evaluate((s) => getComputedStyle(document.querySelector(s)).visibility, card(c)), "hidden", "a click of the slide does not start a triggered effect");
    await page.click(card(b));
    await page.waitForFunction((s) => getComputedStyle(document.querySelector(s)).visibility === "visible", card(c));
    assert.equal(await page.evaluate(() => document.getElementById("slide-show-overlay").hidden), false, "the click of the trigger does not move the show on");
  }],

  ["the outline view lists titles and lines, Enter adds a row, Tab turns a title into a line and Shift+Tab a line into a slide", async (page) => {
    await page.click("#slide-title-zone");
    await page.keyboard.type("첫째");
    await page.click("#slide-lower-zone");
    await page.keyboard.type("가");
    await page.keyboard.press("Enter");
    await page.keyboard.type("나");
    await act(page, "view-outline");
    await page.waitForSelector("#slide-outline:not([hidden]) .slide-outline-row");
    const rows = () => page.evaluate(() => [...document.querySelectorAll("#slide-outline .slide-outline-row")].map((r) => `${r.dataset.level}:${r.textContent}`));
    assert.deepEqual(await rows(), ["0:첫째", "1:가", "1:나"]);
    // The first row is focused: Enter adds a title, which Tab turns into a line of the slide before it, typing goes into the deck.
    await page.keyboard.press("Enter");
    await page.keyboard.type("둘째");
    assert.deepEqual(await rows(), ["0:첫째", "0:둘째", "1:가", "1:나"]);
    assert.equal(await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide().title), "첫째");
    assert.equal(await page.evaluate(() => document.querySelector('#slide-thumb-list').children.length), 2, "the new title is a slide");
    await page.keyboard.press("Shift+Tab");
    await page.keyboard.press("Tab");
    assert.deepEqual(await rows(), ["0:첫째", "1:둘째", "1:가", "1:나"]);
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Shift+Tab");
    assert.deepEqual(await rows(), ["0:첫째", "1:둘째", "0:가", "1:나"]);
    const deck = await page.evaluate(() => [...document.querySelectorAll("#slide-thumb-list .slide-thumb-title")].map((t) => t.textContent));
    assert.deepEqual(deck, ["첫째", "가"]);
    await act(page, "view-normal");
    await page.waitForSelector("#slide-outline[hidden]", { state: "attached" });
    assert.equal(await page.evaluate(() => document.getElementById("slide-workspace").hidden), false);
  }],

  ["the outline never removes a slide that has objects", async (page) => {
    await page.evaluate(() => {
      const canvas = window.__EASYOFFICE_SLIDE_CANVAS__;
      canvas.currentSlide().title = "하나";
    });
    await addBox(page, {});
    await page.evaluate(() => document.getElementById("btn-slide-duplicate")?.click());
    await page.evaluate(() => { window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide().title = "둘"; });
    await act(page, "view-outline");
    await page.waitForSelector("#slide-outline:not([hidden]) .slide-outline-row");
    const second = page.locator("#slide-outline .slide-outline-row").nth(1);
    await second.click();
    await page.keyboard.press("Tab");
    assert.equal(await page.evaluate(() => document.querySelector("#slide-thumb-list").children.length), 2, "the slide with an object stays");
    assert.match(await page.textContent("#status-command-feedback"), /개체가 있는 슬라이드/);
  }],

  ["a line past 4,096 characters makes the outline read-only and nothing is cut away", async (page) => {
    await page.evaluate(() => { document.getElementById("slide-lower-zone").textContent = "x".repeat(5000); });
    await act(page, "view-outline");
    await page.waitForSelector("#slide-outline:not([hidden]) .slide-outline-row");
    assert.equal(await page.getAttribute("#slide-outline", "data-readonly"), "1");
    assert.equal(await page.locator("#slide-outline [contenteditable]").count(), 0, "no row can be typed into");
    await page.locator("#slide-outline .slide-outline-row").first().focus();
    await page.keyboard.press("Enter");
    assert.equal(await page.locator("#slide-outline .slide-outline-row").count(), 2, "Enter adds no row");
    assert.match(await page.textContent("#status-command-feedback"), /개요에서 편집할 수 없습니다|읽기만/);
    await act(page, "view-normal");
    assert.equal(await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide().lower.length), 5000);
  }],

  ["a row of the outline takes 4,096 characters and refuses the one past them", async (page) => {
    await page.evaluate(() => { document.getElementById("slide-lower-zone").textContent = "x".repeat(4095); });
    await act(page, "view-outline");
    await page.waitForSelector("#slide-outline:not([hidden]) .slide-outline-row");
    assert.equal(await page.getAttribute("#slide-outline", "data-readonly"), "0");
    await page.locator("#slide-outline .slide-outline-row").nth(1).click();
    await page.keyboard.press("End");
    await page.keyboard.type("ab");
    assert.equal(await page.evaluate(() => document.querySelectorAll("#slide-outline .slide-outline-row")[1].textContent.length), 4096);
    assert.equal(await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide().lower.length), 4096, "the deck holds what the row holds");
  }],

  ["a rehearsal keeps the time of each slide shown and 예 sets the waits of the slides", async (page) => {
    await page.evaluate(() => document.getElementById("btn-slide-duplicate")?.click());
    await act(page, "rehearse");
    await page.waitForSelector("#slide-rehearse-bar:not([hidden])");
    await page.waitForTimeout(700);
    await page.keyboard.press("Space");
    await page.waitForTimeout(400);
    await page.keyboard.press("Escape");
    await page.waitForSelector("#slide-rehearse-dialog[open]");
    assert.match(await page.textContent("#slide-rehearse-message"), /슬라이드 쇼 총 시간은 0:00:0[0-9]입니다\. 새 슬라이드 시간을 저장하시겠습니까\?/);
    await page.click("#btn-slide-rehearse-yes");
    const waits = [];
    for (const i of [0, 1]) {
      await page.click(`#slide-thumb-list [data-slide-idx="${i}"]`);
      waits.push(await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide().advanceAfterMs));
    }
    assert.ok(waits[0] >= 600 && waits[0] < 3000, `the first slide waited as long as it was shown: ${waits}`);
    assert.ok(waits[1] >= 300 && waits[1] < 3000, `the second slide too: ${waits}`);
  }],

  ["a rehearsal answered 아니요 leaves the waits of the slides as they were", async (page) => {
    await page.evaluate(() => document.getElementById("btn-slide-duplicate")?.click());
    await act(page, "rehearse");
    await page.waitForSelector("#slide-rehearse-bar:not([hidden])");
    await page.waitForTimeout(300);
    await page.keyboard.press("Escape");
    await page.waitForSelector("#slide-rehearse-dialog[open]");
    await page.click("#btn-slide-rehearse-no");
    await page.click('#slide-thumb-list [data-slide-idx="0"]');
    assert.equal(await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide().advanceAfterMs), undefined);
  }],

  ["the print preview of a deck puts 6 slides on an A4 page inside its margins, and a notes page holds the slide over its notes", async (page) => {
    await page.click("#slide-title-zone");
    await page.keyboard.type("분기 실적");
    await page.click("#slide-lower-zone");
    await page.keyboard.type("매출 요약");
    await page.keyboard.press("Enter");
    await page.keyboard.type("세부 항목");
    await page.evaluate(() => {
      window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide().notes = "발표자 메모";
      const dup = document.getElementById("btn-slide-duplicate");
      for (let i = 0; i < 6; i += 1) dup?.click();
    });
    // Configure handout header/footer via real `#slide-footer-dialog` keyboard tab navigation.
    await act(page, "header-footer");
    await page.waitForSelector("#slide-footer-dialog[open]");
    await page.focus("#slide-footer-tab-slide");
    await page.keyboard.press("ArrowRight");
    assert.equal(await page.evaluate(() => document.activeElement?.id), "slide-footer-tab-handout", "ArrowRight moves focus to 메모 및 유인물 tab");
    assert.equal(await page.evaluate(() => document.getElementById("btn-slide-footer-ok").hidden), true);
    assert.equal(await page.evaluate(() => document.getElementById("btn-slide-footer-all").classList.contains("dialog-btn-primary")), true);
    await page.check("#slide-hf-date");
    await page.selectOption("#slide-hf-date-kind", "fixed");
    await page.fill("#slide-hf-date-text", "2026-12-03");
    await page.check("#slide-hf-header-on");
    await page.fill("#slide-hf-header", "분기 보고서");
    await page.check("#slide-hf-footer-on");
    await page.fill("#slide-hf-footer", "대외비");
    await page.check("#slide-hf-number");
    await page.click("#btn-slide-footer-all");
    await page.waitForSelector("#slide-footer-dialog:not([open])", { state: "attached" });

    await page.evaluate(() => window.__EASYOFFICE_PRINT_PREVIEW__.open());
    await page.waitForSelector("#print-preview-stage .print-preview-sheet");
    assert.equal(await page.evaluate(() => document.getElementById("pp-layout-group").hidden), false);
    await page.selectOption("#pp-layout", "handout6");
    await page.waitForFunction(() => document.querySelectorAll("#print-preview-stage .print-preview-sheet").length === 2);
    const cells = await page.evaluate(() => {
      const sheet = document.querySelector("#print-preview-stage .print-preview-sheet");
      const s = sheet.getBoundingClientRect();
      const probe = getComputedStyle(sheet.querySelector(".slide-stage"));
      const frame = sheet.querySelector(".eo-print-handout-slide").getBoundingClientRect();
      return { probe: [probe.aspectRatio, probe.height, probe.display, probe.maxHeight, probe.minHeight, frame.height, frame.width], page: { w: s.width, h: s.height }, stages: [...sheet.querySelectorAll(".slide-stage")].map((e) => { const r = e.getBoundingClientRect(); return { l: r.left - s.left, t: r.top - s.top, w: r.width, h: r.height }; }) };
    });
    assert.equal(cells.stages.length, 6);
    const mm = cells.page.w / 210;
    for (const st of cells.stages) {
      assert.ok(st.l >= 11 * mm && st.l + st.w <= cells.page.w - 11 * mm && st.t >= 11 * mm && st.t + st.h <= cells.page.h - 11 * mm, `inside the margins: ${JSON.stringify(st)}`);
      assert.ok(Math.abs(st.w / st.h - 16 / 9) < 0.05, `the slide keeps its ratio: ${JSON.stringify(st)} ${JSON.stringify(cells.probe)}`);
    }
    const overlap = (p, q) => p.l < q.l + q.w - 1 && q.l < p.l + p.w - 1 && p.t < q.t + q.h - 1 && q.t < p.t + p.h - 1;
    for (let i = 0; i < 6; i += 1) for (let j = i + 1; j < 6; j += 1) assert.equal(overlap(cells.stages[i], cells.stages[j]), false, `${i} and ${j} overlap`);
    await page.selectOption("#pp-layout", "notes");
    await page.waitForFunction(() => document.querySelectorAll("#print-preview-stage .print-preview-sheet").length === 7);
    const notes = await page.evaluate(() => {
      const sheet = document.querySelector("#print-preview-stage .print-preview-sheet");
      const stage = sheet.querySelector(".slide-stage").getBoundingClientRect();
      const text = sheet.querySelector(".eo-print-handout-notes");
      return { text: text.textContent, below: text.getBoundingClientRect().top >= stage.bottom - 1 };
    });
    assert.equal(notes.text, "발표자 메모");
    assert.equal(notes.below, true);
    await page.selectOption("#pp-layout", "handout3");
    await page.waitForFunction(() => document.querySelectorAll("#print-preview-stage .print-preview-sheet").length === 3);
    assert.equal(await page.locator("#print-preview-stage .print-preview-sheet:first-child .eo-print-handout-lines").count(), 3);
    await page.selectOption("#pp-layout", "outline");
    await page.waitForSelector("#print-preview-stage .eo-print-outline-slide");
    const outlineInfo = await page.evaluate(() => {
      const sheet = document.querySelector("#print-preview-stage .print-preview-sheet");
      return {
        slides: document.querySelectorAll("#print-preview-stage .eo-print-outline-slide").length,
        firstBullets: [...sheet.querySelectorAll(".eo-print-outline-slide:first-child .eo-print-outline-item")].map((li) => li.textContent),
        header: sheet.querySelector(".eo-print-handout-header")?.textContent || "",
        date: sheet.querySelector(".eo-print-handout-date")?.textContent || "",
        footer: sheet.querySelector(".eo-print-handout-footer")?.textContent || "",
        page: sheet.querySelector(".eo-print-handout-page")?.textContent || "",
      };
    });
    assert.equal(outlineInfo.slides, 7);
    assert.deepEqual(outlineInfo.firstBullets, ["매출 요약", "세부 항목"], "real slide.lower bullets appear in outline print");
    assert.equal(outlineInfo.header, "분기 보고서");
    assert.equal(outlineInfo.date, "2026-12-03");
    assert.equal(outlineInfo.footer, "대외비");
    assert.equal(outlineInfo.page, "1");
    await page.click("#btn-pp-close");
    await page.evaluate(() => document.querySelector('[data-studio-menu-cmd="studio-undo"]')?.click());
    assert.equal(await page.evaluate(() => window.__EASYOFFICE_SLIDE_HANDOUT__.handoutHeaderFooter().header), "", "undo reverts handout header");
  }],

  ["slide media keeps its blob URL on pane leave and bfcache pagehide, and revokes it in WebKit on pagehide and reload", async (page) => {
    // Minimal valid 48-byte PCM WAV (1ch, 8000 Hz, 8-bit, 4 silence samples) so WebKit `<audio>` decodes metadata.
    const wavBytes = Buffer.from([
      0x52, 0x49, 0x46, 0x46, 40, 0, 0, 0, 0x57, 0x41, 0x56, 0x45,
      0x66, 0x6d, 0x74, 0x20, 16, 0, 0, 0, 1, 0, 1, 0, 0x40, 0x1f, 0, 0, 0x40, 0x1f, 0, 0, 1, 0, 8, 0,
      0x64, 0x61, 0x74, 0x61, 4, 0, 0, 0, 0x80, 0x80, 0x80, 0x80,
    ]);
    const uploadAudio = async (name) => {
      await page.setInputFiles("#slide-audio-file-input", { name, mimeType: "audio/wav", buffer: wavBytes });
      await page.waitForSelector('#slide-canvas-layer audio.slide-el-media[src^="blob:"]');
      return page.evaluate(() => {
        const els = window.__EASYOFFICE_SLIDE_CANVAS__.getElements();
        const el = els[els.length - 1];
        const players = document.querySelectorAll("#slide-canvas-layer audio.slide-el-media");
        const src = players[players.length - 1]?.getAttribute("src") || "";
        return { mediaId: el?.mediaId || "", src };
      });
    };
    const probeAudioBlob = (url) => page.evaluate((u) => new Promise((resolve) => {
      const a = document.createElement("audio");
      const timer = setTimeout(() => { a.removeAttribute("src"); a.load(); resolve("timeout"); }, 3000);
      const finish = (status) => { clearTimeout(timer); a.removeAttribute("src"); a.load(); resolve(status); };
      a.addEventListener("loadedmetadata", () => finish("loaded"));
      a.addEventListener("error", () => finish("error"));
      a.setAttribute("preload", "metadata");
      a.setAttribute("src", u);
    }), url);

    const first = await uploadAudio("clip1.wav");
    assert.match(first.src, /^blob:/);
    assert.equal(await probeAudioBlob(first.src), "loaded", "real WebKit audio loads the live blob URL");

    // Leaving the SLIDE pane (closeAll) and persisted bfcache pagehide keep the clip and blob URL alive.
    await page.evaluate(() => {
      window.__EASYOFFICE_SLIDE_CANVAS__.onLeaveModule();
      window.dispatchEvent(new PageTransitionEvent("pagehide", { persisted: true }));
    });
    assert.equal(await page.evaluate((id) => Boolean(window.__EASYOFFICE_SLIDE_MEDIA__.clipOf(id)), first.mediaId), true);
    assert.equal(await probeAudioBlob(first.src), "loaded", "blob URL stays loadable after leave/bfcache");

    // Non-persisted pagehide clears the registry and WebKit refuses loading the revoked blob URL.
    await page.evaluate(() => window.dispatchEvent(new PageTransitionEvent("pagehide", { persisted: false })));
    assert.equal(await page.evaluate((id) => window.__EASYOFFICE_SLIDE_MEDIA__.clipOf(id), first.mediaId), null);
    assert.equal(await probeAudioBlob(first.src), "error", "revoked blob URL fails to load in WebKit");

    // Real WebKit page teardown (reload) fires pagehide and revokes active clip blob URLs automatically.
    const second = await uploadAudio("clip2.wav");
    assert.match(second.src, /^blob:/);
    await page.evaluate(() => {
      sessionStorage.setItem("__eo_revoked_probe", "[]");
      const orig = URL.revokeObjectURL.bind(URL);
      URL.revokeObjectURL = (u) => {
        const seen = JSON.parse(sessionStorage.getItem("__eo_revoked_probe") || "[]");
        seen.push(String(u));
        sessionStorage.setItem("__eo_revoked_probe", JSON.stringify(seen));
        return orig(u);
      };
    });
    await page.reload({ waitUntil: "domcontentloaded" });
    const revokedOnUnload = await page.evaluate(() => JSON.parse(sessionStorage.getItem("__eo_revoked_probe") || "[]"));
    assert.ok(revokedOnUnload.includes(second.src), `WebKit pagehide on reload revoked ${second.src}: ${JSON.stringify(revokedOnUnload)}`);
  }],

  // PD-443: 글꼴 크기 크게·작게, 취소선, 문자 간격, 전환 타이밍 and the previews, in real layout.
  ["글꼴 크기 크게 and 작게 resize the glyphs the browser lays out, with the keys and as one undo step", async (page) => {
    const id = await addBox(page, { text: "가나다라마바사", fontSizePt: 18 });
    await page.evaluate((i) => window.__EASYOFFICE_SLIDE_CANVAS__.selectElement(i), id);
    const box = () => page.evaluate(() => {
      const node = document.querySelector("#slide-canvas-layer .slide-el-textbox");
      const range = document.createRange();
      range.selectNodeContents(node);
      return { size: getComputedStyle(node).fontSize, width: range.getBoundingClientRect().width };
    });
    const before = await box();
    await page.keyboard.press("Control+Shift+>");
    const bigger = await box();
    assert.ok(parseFloat(bigger.size) > parseFloat(before.size), JSON.stringify([before, bigger]));
    assert.ok(bigger.width > before.width, "the text takes more room");
    assert.equal(await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.getElements()[0].fontSizePt), 20);
    await act(page, "font-shrink");
    await act(page, "font-shrink");
    assert.equal(await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.getElements()[0].fontSizePt), 16);
    assert.ok((await box()).width < before.width, "smaller than it began");
  }],

  ["취소선 draws a line through the text and 문자 간격 spreads and tightens the glyphs in real layout", async (page) => {
    const id = await addBox(page, { text: "ABCDEFGH", fontSizePt: 24 });
    await page.evaluate((i) => window.__EASYOFFICE_SLIDE_CANVAS__.selectElement(i), id);
    const metrics = () => page.evaluate(() => {
      const node = document.querySelector("#slide-canvas-layer .slide-el-textbox");
      const range = document.createRange();
      range.selectNodeContents(node);
      const s = getComputedStyle(node);
      return { width: range.getBoundingClientRect().width, line: s.textDecorationLine, spacing: s.letterSpacing };
    });
    const plain = await metrics();
    assert.ok(!plain.line.includes("line-through"));
    await act(page, "font-strike");
    assert.ok((await metrics()).line.includes("line-through"), "the line is drawn");
    await act(page, "char-spacing:very-loose");
    const loose = await metrics();
    assert.ok(loose.width > plain.width + 8 * 6 * 0.9, `6 pt more after each of 8 glyphs: ${JSON.stringify([plain, loose])}`);
    await act(page, "char-spacing:tight");
    const tight = await metrics();
    assert.ok(tight.width < plain.width, `1.5 pt less after each glyph: ${JSON.stringify([plain, tight])}`);
    await act(page, "char-spacing:normal");
    assert.ok(Math.abs((await metrics()).width - plain.width) < 0.5, "표준 puts the spacing back");
  }],

  ["기타 간격 and the selected text: only the selected glyphs are struck through and spread", async (page) => {
    const id = await addBox(page, { text: "ABCDEF", fontSizePt: 24 });
    await page.evaluate((i) => {
      window.__EASYOFFICE_SLIDE_CANVAS__.selectElement(i);
      window.__EASYOFFICE_SLIDE_CANVAS__.getElements()[0]._eoRunSelection = [1, 3];
    }, id);
    await act(page, "font-strike");
    const runs = await page.evaluate(() => [...document.querySelectorAll("#slide-canvas-layer .slide-run")].map((r) => [r.textContent, getComputedStyle(r).textDecorationLine]));
    assert.deepEqual(runs.map((r) => [r[0], r[1].includes("line-through")]), [["A", false], ["BC", true], ["DEF", false]]);
    await act(page, "char-spacing-dialog");
    await page.waitForSelector("#slide-spacing-dialog[open]");
    await page.selectOption("#slide-spacing-kind", "expanded");
    await page.fill("#slide-spacing-value", "4");
    await page.click("#btn-slide-spacing-ok");
    const spacing = await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.getElements()[0].spc);
    assert.equal(spacing, 400, "no selection is left once the dialog took the focus, so the whole object takes it");
  }],

  ["전환 미리 보기 runs the slide's own CSS animation for its run time over the previous slide, then goes", async (page) => {
    await page.evaluate(() => document.getElementById("btn-add-slide")?.click());
    await page.evaluate(() => {
      Object.assign(window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide(), { transition: "wipe", transitionDir: "top", transitionMs: 1500 });
    });
    await act(page, "transition-preview");
    await page.waitForSelector("#slide-stage-box .slide-preview-layer");
    const anim = await page.evaluate(() => {
      const frames = document.querySelectorAll("#slide-stage-box .slide-preview-layer .slide-show-frame");
      const s = getComputedStyle(frames[frames.length - 1]);
      return { count: frames.length, name: s.animationName, duration: s.animationDuration, position: s.position };
    });
    assert.deepEqual(anim, { count: 2, name: "slide-show-wipe", duration: "1.5s", position: "absolute" });
    const box = await rect(page, "#slide-stage-box");
    const layer = await rect(page, "#slide-stage-box .slide-preview-layer");
    assert.ok(Math.abs(layer.width - box.width) < 3 && Math.abs(layer.height - box.height) < 3, "the preview fills the stage");
    await page.waitForSelector("#slide-stage-box .slide-preview-layer", { state: "detached", timeout: 6000 });
    assert.equal(await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide().transitionMs), 1500, "nothing was written");
  }],

  ["애니메이션 미리 보기 plays the entrance effect with no click and takes the copy away", async (page) => {
    const id = await addBox(page, { text: "나타남" });
    await page.evaluate((i) => {
      window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide().anims = [{ target: i, class: "entrance", effect: "fade", start: "onClick", durationMs: 400, delayMs: 0, direction: "bottom" }];
    }, id);
    await act(page, "anim-preview");
    await page.waitForSelector("#slide-stage-box .slide-preview-layer");
    const state = () => page.evaluate((i) => {
      const card = document.querySelector(`#slide-stage-box .slide-preview-layer [data-element-id="${i}"]`);
      return card ? { visibility: card.style.visibility, opacity: getComputedStyle(card).opacity } : null;
    }, id);
    await page.waitForFunction((i) => {
      const card = document.querySelector(`#slide-stage-box .slide-preview-layer [data-element-id="${i}"]`);
      return card && getComputedStyle(card).visibility === "visible" && Number(getComputedStyle(card).opacity) > 0.9;
    }, id, { timeout: 4000 });
    assert.ok((await state()) === null || (await state()).visibility === "visible");
    await page.waitForSelector("#slide-stage-box .slide-preview-layer", { state: "detached", timeout: 6000 });
  }],

  ["화면 전환 takes 기간 and a sound file from the real file picker, and the saved payload names the sound", async (page) => {
    await act(page, "transition-dialog");
    await page.waitForSelector("#slide-trans-dialog[open]");
    await page.fill("#slide-trans-duration", "2.25");
    const wav = Buffer.alloc(64, 1);
    wav.write("RIFF", 0);
    wav.write("WAVE", 8);
    await page.selectOption("#slide-trans-sound", "other");
    await page.setInputFiles("#slide-trans-sound-file", { name: "종소리.wav", mimeType: "audio/wav", buffer: wav });
    await page.waitForFunction(() => [...document.querySelectorAll("#slide-trans-sound option")].some((o) => o.textContent === "종소리"));
    assert.equal(await page.evaluate(() => document.getElementById("slide-trans-sound").value), "current");
    await page.click("#btn-slide-trans-ok");
    const slide = await page.evaluate(() => {
      const s = window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide();
      const wire = window.__EASYOFFICE_SLIDE_CANVAS_CODEC__.serializeDeckPayload([s], document, (n) => n.textContent);
      return { ms: s.transitionMs, name: s.transitionSound?.name, ref: wire.slides[0].transitionSound?.mediaRef, media: wire.media?.length };
    });
    assert.deepEqual(slide, { ms: 2250, name: "종소리", ref: "med-1", media: 1 });
    await page.evaluate(() => window.__EASYOFFICE_SLIDE_RUN_ACT__("transition-dialog"));
    await page.fill("#slide-trans-duration", "61");
    await page.click("#btn-slide-trans-ok");
    assert.equal(await page.evaluate(() => document.getElementById("slide-trans-dialog").open), true, "61 seconds keeps the dialog open");
    assert.match(await page.textContent("#slide-trans-status"), /0~60초/);
  }],

  ["PD-473: envelope text warp deforms glyph heights in WebKit and p14 3D transitions animate in preview", async (page) => {
    await addBox(page, { text: "ABCDEFG", fontSizePt: 36, wordArt: { warp: { preset: "textFadeRight", adj: {} } } });
    await page.waitForSelector('#slide-canvas-layer .slide-warp[data-warp-mode="envelope"] .slide-warp-glyph');
    const heights = await page.evaluate(() => {
      const gs = [...document.querySelectorAll("#slide-canvas-layer .slide-warp .slide-warp-glyph")];
      return gs.map((g) => g.getBoundingClientRect().height);
    });
    assert.equal(heights.length, 7);
    assert.ok(heights[0] > heights[6] + 4, `left glyph taller than right glyph in textFadeRight: ${JSON.stringify(heights)}`);

    await act(page, "transition-dialog");
    await page.waitForSelector("#slide-trans-dialog[open]");
    await page.selectOption("#slide-trans-effect", "cube");
    await page.fill("#slide-trans-duration", "1.2");
    await page.click("#btn-slide-trans-ok");
    await act(page, "transition-preview");
    await page.waitForSelector("#slide-stage-box .slide-preview-layer .slide-show-frame");
    const anim = await page.evaluate(() => {
      const frame = document.querySelector("#slide-stage-box .slide-preview-layer .slide-show-frame");
      return { transition: frame.dataset.transition, name: getComputedStyle(frame).animationName };
    });
    assert.deepEqual(anim, { transition: "cube", name: "slide-show-cube" });
    await page.waitForSelector("#slide-stage-box .slide-preview-layer", { state: "detached", timeout: 6000 });
  }],
];
