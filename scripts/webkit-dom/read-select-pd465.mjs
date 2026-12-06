import assert from "node:assert/strict";

// PD-465 in a real WebKit with real layout: 읽기 모드 (the columns, the turns, the hidden tools, the read only editor), 읽기용 보기 (the
// show inside the window above the status bar), 열 추가 또는 제거 (the second column the text flows into) and 선택 (the rubber band).

const SEPIA_PAPER = "rgb(244, 236, 216)";
const WORDS = Array.from({ length: 400 }, (_, i) => `단어${i}`).join(" ");
const byText = (x, y) => x.localeCompare(y);
const near = (a, b, what, tol = 2) => assert.ok(Math.abs(a - b) <= tol, `${what}: ${a} is not near ${b}`);
const slideAct = (page, name) => page.evaluate((a) => window.__EASYOFFICE_SLIDE_RUN_ACT__(a), name);

export const docReadingPd465Steps = [
  ["읽기 모드 hides the editing tools, flows the text into columns, turns a window at a time and Esc gives the editor back", async (page) => {
    await page.evaluate((words) => {
      const editor = document.getElementById("doc-editor");
      editor.innerHTML = Array.from({ length: 24 }, () => `<p>${words}</p>`).join("");
    }, WORDS);
    const state = () => page.evaluate(() => {
      const ed = document.getElementById("doc-editor");
      const shown = (sel) => { const el = document.querySelector(sel); return el ? getComputedStyle(el).display !== "none" : false; };
      return {
        menu: shown("#menu-bar"), toolbar: shown("#icon-toolbar"), style: shown("#doc-style-bar"), bar: shown("#doc-reading-bar"),
        editable: ed.getAttribute("contenteditable"), scrollLeft: ed.scrollLeft, clientWidth: ed.clientWidth, scrollWidth: ed.scrollWidth,
        columns: getComputedStyle(ed).columnWidth, counter: document.getElementById("doc-reading-counter").textContent,
      };
    });
    const before = await state();
    assert.equal(before.menu && before.toolbar && before.style, true);
    await page.evaluate(() => document.querySelector('[data-studio-menu-cmd="view-reading"]').click());
    await page.waitForFunction(() => document.getElementById("app").dataset.docReading === "columns");
    const open = await state();
    assert.deepEqual([open.menu, open.toolbar, open.style, open.bar], [false, false, false, true], "the editing tools are hidden");
    assert.equal(open.editable, "false");
    assert.ok(open.scrollWidth > open.clientWidth * 2, `the text runs in columns beyond the window (${open.scrollWidth} vs ${open.clientWidth})`);
    const pages = Number(open.counter.split(" / ")[1]);
    assert.ok(pages >= 3, open.counter);
    const gap = 48;
    await page.keyboard.press("ArrowRight");
    near((await state()).scrollLeft, open.clientWidth + gap, "a turn is a window and a gap", 1);
    assert.match((await state()).counter, /^2 \//);
    await page.click("#btn-doc-reading-prev");
    near((await state()).scrollLeft, 0, "back to the first window", 1);
    await page.keyboard.press("End");
    near((await state()).scrollLeft, (pages - 1) * (open.clientWidth + gap), "the last window", 2);
    // The document cannot be changed: typing and a bold shortcut leave it as it is.
    const html = await page.evaluate(() => document.getElementById("doc-editor").innerHTML);
    await page.keyboard.type("가나다");
    await page.keyboard.press("Control+b");
    assert.equal(await page.evaluate(() => document.getElementById("doc-editor").innerHTML), html);
    await page.keyboard.press("Escape");
    const after = await state();
    assert.deepEqual([after.menu, after.toolbar, after.style, after.bar], [true, true, true, false]);
    assert.equal(after.editable, "true");
    assert.equal(after.scrollLeft, 0);
  }],

  ["읽기 모드 with a narrow column width has more windows than a wide one, and the sepia and inverse colors paint the page", async (page) => {
    await page.evaluate((words) => {
      document.getElementById("doc-editor").innerHTML = Array.from({ length: 24 }, () => `<p>${words}</p>`).join("");
    }, WORDS);
    const count = () => page.evaluate(() => Number(document.getElementById("doc-reading-counter").textContent.split(" / ")[1]));
    await page.evaluate(() => document.querySelector('[data-studio-menu-cmd="view-reading"]').click());
    await page.waitForFunction(() => document.getElementById("app").dataset.docReading === "columns");
    await page.evaluate(() => document.querySelector('[data-doc-reading-act="width:wide"]').click());
    const wide = await count();
    await page.evaluate(() => document.querySelector('[data-doc-reading-act="width:narrow"]').click());
    const narrow = await count();
    assert.ok(narrow > wide, `narrow ${narrow} > wide ${wide}`);
    await page.evaluate(() => document.querySelector('[data-doc-reading-act="color:sepia"]').click());
    assert.equal(await page.evaluate(() => getComputedStyle(document.getElementById("doc-editor")).backgroundColor), SEPIA_PAPER);
    await page.evaluate(() => document.querySelector('[data-doc-reading-act="color:inverse"]').click());
    const inverse = await page.evaluate(() => getComputedStyle(document.getElementById("doc-editor")).backgroundColor);
    assert.notEqual(inverse, SEPIA_PAPER);
    await page.evaluate(() => document.querySelector('[data-doc-reading-act="layout:paper"]').click());
    const paper = await page.evaluate(() => {
      const ed = document.getElementById("doc-editor");
      return { overflow: ed.scrollWidth - ed.clientWidth, counter: getComputedStyle(document.getElementById("doc-reading-counter")).display, menu: getComputedStyle(document.getElementById("menu-bar")).display };
    });
    assert.ok(paper.overflow <= 1, "the paper layout is one column of pages");
    assert.equal(paper.counter, "none");
    assert.equal(paper.menu, "none");
    await page.evaluate(() => document.querySelector('[data-doc-reading-act="edit"]').click());
    await page.waitForFunction(() => document.getElementById("app").dataset.docReading === undefined);
  }],

  ["읽기 모드 overrides inline multi-column and asymmetric column styles so 좁게/넓게 and paging still work", async (page) => {
    await page.evaluate((words) => {
      const ed = document.getElementById("doc-editor");
      ed.innerHTML = Array.from({ length: 24 }, () => `<p>${words}</p>`).join("");
      ed.style.columnCount = "2";
      ed.style.columnGap = "12px";
      ed.style.columnRule = "1px solid rgb(0, 0, 0)";
      ed.style.minHeight = "1200px";
      ed.dataset.eoColNarrow = "first";
      ed.style.setProperty("--col-w1", "50fr");
      ed.style.setProperty("--col-w2", "100fr");
    }, WORDS);
    const count = () => page.evaluate(() => Number(document.getElementById("doc-reading-counter").textContent.split(" / ")[1]));
    await page.evaluate(() => document.querySelector('[data-studio-menu-cmd="view-reading"]').click());
    await page.waitForFunction(() => document.getElementById("app").dataset.docReading === "columns");
    const styled = await page.evaluate(() => {
      const ed = document.getElementById("doc-editor");
      const cs = getComputedStyle(ed);
      return {
        display: cs.display,
        columnCount: cs.columnCount,
        columnGap: cs.columnGap,
        columnRuleStyle: cs.columnRuleStyle,
        minHeight: cs.minHeight,
        clientWidth: ed.clientWidth,
        scrollWidth: ed.scrollWidth,
      };
    });
    assert.equal(styled.display, "block", "asymmetric grid display is overridden in reading columns");
    assert.equal(styled.columnCount, "auto", "inline column-count is overridden");
    assert.equal(styled.columnGap, "48px", "inline column-gap is overridden");
    assert.equal(styled.columnRuleStyle, "none", "inline column-rule is cleared");
    assert.equal(styled.minHeight, "0px", "inline min-height is overridden");
    assert.ok(styled.scrollWidth > styled.clientWidth * 2, `reading columns paginate horizontally (${styled.scrollWidth} vs ${styled.clientWidth})`);

    await page.evaluate(() => document.querySelector('[data-doc-reading-act="width:wide"]').click());
    const wide = await count();
    await page.evaluate(() => document.querySelector('[data-doc-reading-act="width:narrow"]').click());
    const narrow = await count();
    assert.ok(narrow > wide, `narrow ${narrow} > wide ${wide} even with inline multi-column styles`);

    await page.keyboard.press("ArrowRight");
    const scrolled = await page.evaluate(() => document.getElementById("doc-editor").scrollLeft);
    near(scrolled, styled.clientWidth + 48, "paging scrolls cleanly by one window + gap", 2);

    await page.keyboard.press("Escape");
    await page.waitForFunction(() => document.getElementById("app").dataset.docReading === undefined);
    const restored = await page.evaluate(() => {
      const ed = document.getElementById("doc-editor");
      return { count: ed.style.columnCount, gap: ed.style.columnGap, rule: ed.style.columnRule, narrow: ed.dataset.eoColNarrow };
    });
    assert.equal(restored.count, "2");
    assert.equal(restored.gap, "12px");
    assert.match(restored.rule, /solid/);
    assert.equal(restored.narrow, "first");
  }],
];

const addBox = (page, spec) => page.evaluate((s) => window.__EASYOFFICE_SLIDE_CANVAS__.addElement({ kind: "textbox", x: 40, y: 40, w: 300, h: 80, text: "글", fontSizePt: 18, ...s })?.id, spec);
const select = (page, ids) => page.evaluate((list) => window.__EASYOFFICE_SLIDE_CANVAS__.setSelectedIds(list), ids);

export const slidePd465Steps = [
  ["열 추가 또는 제거 flows the text of a box into a second column in the browser's layout, keeps column-fill: auto and box containment, and 한 열 takes it back", async (page) => {
    const id = await addBox(page, { x: 40, y: 180, w: 480, h: 180, fontSizePt: 12, text: WORDS.slice(0, 110) });
    await select(page, [id]);
    const geometry = (targetId = id) => page.evaluate((i) => {
      const card = document.querySelector(`#slide-canvas-layer [data-element-id="${i}"]`);
      const node = card.querySelector(".slide-el-textbox, .slide-el-shape-text");
      const range = document.createRange();
      range.selectNodeContents(node);
      const box = node.getBoundingClientRect();
      const cardBox = card.getBoundingClientRect();
      const rects = [...range.getClientRects()];
      return {
        box: { l: box.left, r: box.right, b: box.bottom, w: box.width },
        card: { b: cardBox.bottom },
        right: Math.max(...rects.map((r) => r.right)),
        farLeft: Math.max(...rects.map((r) => r.left)),
        columnCount: getComputedStyle(node).columnCount,
        overflowY: node.scrollHeight - node.clientHeight,
      };
    }, targetId);
    const one = await geometry();
    assert.ok(one.farLeft < one.box.l + one.box.w / 2, "one column: every line starts in the left half");
    await slideAct(page, "text-cols:two");
    const two = await geometry();
    assert.equal(two.columnCount, "2");
    assert.ok(two.farLeft > two.box.l + two.box.w / 2 - 2, `two columns: a line starts in the right column (${two.farLeft} vs ${two.box.l + two.box.w / 2})`);
    assert.ok(two.right <= two.box.r + 1, "the text stays inside the box horizontally");
    assert.ok(two.box.b <= two.card.b + 1, "the text box stays inside its card vertically");
    await slideAct(page, "text-cols:three");
    const three = await geometry();
    assert.equal(three.columnCount, "3");
    assert.ok(three.farLeft > two.box.l + two.box.w / 2, "three columns: the lines run on past the middle");
    await slideAct(page, "text-cols:one");
    const back = await geometry();
    assert.ok(back.farLeft < back.box.l + back.box.w / 2);

    // Short text with two columns stays in column 1 (`column-fill: auto`, never balanced across columns),
    // and overflowing text in a multi-column shape stays clipped inside the shape card vertically.
    const shortId = await addBox(page, { x: 40, y: 20, w: 300, h: 150, fontSizePt: 12, text: "첫줄\n둘째줄" });
    const shapeId = await page.evaluate((text) => window.__EASYOFFICE_SLIDE_CANVAS__.addElement({ kind: "shape", shapeType: "rect", x: 400, y: 40, w: 220, h: 100, fontSizePt: 12, text })?.id, WORDS.slice(0, 260));
    await select(page, [shortId, shapeId]);
    await slideAct(page, "text-cols:two");
    const shortBox = await geometry(shortId);
    assert.ok(shortBox.farLeft < shortBox.box.l + shortBox.box.w / 2, `short 2-line text stays in column 1 (${shortBox.farLeft} vs ${shortBox.box.l + shortBox.box.w / 2})`);
    const shapeBox = await geometry(shapeId);
    assert.ok(shapeBox.box.b <= shapeBox.card.b + 1, `overflowing multi-column shape text stays inside the shape (${shapeBox.box.b} <= ${shapeBox.card.b})`);
  }],

  ["읽기용 보기 plays inside the window above the status bar, with the controls in the status bar and Esc to leave", async (page) => {
    await page.evaluate(() => document.getElementById("btn-add-slide")?.click());
    await page.evaluate(() => document.querySelector('#slide-thumb-list .slide-thumb[data-slide-idx="0"]').click());
    await slideAct(page, "view-reading");
    await page.waitForSelector("#slide-show-overlay:not([hidden])");
    const rects = await page.evaluate(() => {
      const r = (sel) => { const b = document.querySelector(sel).getBoundingClientRect(); return { l: b.left, t: b.top, r: b.right, b: b.bottom, w: b.width, h: b.height }; };
      return { overlay: r("#slide-show-overlay"), status: r("#status-bar"), view: r("#slide-show-viewport"), reading: r("#status-reading-view"), menu: r("#btn-status-reading-menu"), fullscreen: document.fullscreenElement !== null, vh: window.innerHeight, vw: window.innerWidth };
    });
    assert.equal(rects.fullscreen, false);
    near(rects.overlay.b, rects.status.t, "the view ends where the status bar starts");
    near(rects.overlay.t, 0, "the view starts at the top of the window");
    assert.ok(rects.reading.w > 40 && rects.reading.h > 10, "the controls are in the status bar");
    assert.ok(rects.reading.t >= rects.status.t - 1 && rects.reading.b <= rects.status.b + 1, "inside the status bar");
    assert.ok(rects.view.b <= rects.overlay.b + 1 && rects.view.w > 100);
    assert.match(await page.textContent("#status-reading-counter"), /^1 \/ 2$/);
    await page.click("#btn-status-reading-next");
    assert.match(await page.textContent("#status-reading-counter"), /^2 \/ 2$/);
    await page.click("#btn-status-reading-menu");
    const menu = await page.evaluate(() => { const b = document.getElementById("status-reading-menu").getBoundingClientRect(); const s = document.getElementById("status-bar").getBoundingClientRect(); return { l: b.left, r: b.right, t: b.top, b: b.bottom, w: b.width, h: b.height, status: s.top, vw: window.innerWidth }; });
    assert.ok(menu.w > 60 && menu.h > 40 && menu.b <= menu.status + 1 && menu.r <= menu.vw + 1 && menu.t >= 0, JSON.stringify(menu));
    await page.click('[data-reading-act="exit"]');
    assert.equal(await page.evaluate(() => document.getElementById("slide-show-overlay").hidden), true);
    assert.equal(await page.evaluate(() => document.getElementById("status-reading-view").hidden), true);
  }],

  ["선택: 모두 선택 takes every object, and 개체 선택 draws a band that takes the objects it encloses", async (page) => {
    const a = await addBox(page, { x: 30, y: 20, w: 100, h: 40, text: "가" });
    const b = await addBox(page, { x: 300, y: 200, w: 100, h: 40, text: "나" });
    const selected = () => page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.getSelectedIds());
    await select(page, []);
    await slideAct(page, "select-all");
    const all = await selected();
    assert.ok(all.includes(a) && all.includes(b));
    await select(page, []);
    await slideAct(page, "select-objects");
    const rect = (sel) => page.evaluate((s) => { const r = document.querySelector(s).getBoundingClientRect(); return { l: r.left, t: r.top, r: r.right, b: r.bottom }; }, sel);
    const stage = await rect("#slide-stage-box");
    const first = await rect(`#slide-canvas-layer [data-element-id="${a}"]`);
    const second = await rect(`#slide-canvas-layer [data-element-id="${b}"]`);
    // A band around the first box only.
    await page.mouse.move(stage.l + 2, stage.t + 2);
    await page.mouse.down();
    await page.mouse.move(first.r + 6, first.b + 6, { steps: 4 });
    assert.equal(await page.evaluate(() => document.querySelectorAll(".slide-marquee").length), 1, "the band is drawn while the button is down");
    await page.mouse.up();
    assert.equal(await page.evaluate(() => document.querySelectorAll(".slide-marquee").length), 0);
    assert.deepEqual(await selected(), [a]);
    // A band that cuts the second box takes nothing of it.
    await page.mouse.move(stage.l + 2, stage.t + 2);
    await page.mouse.down();
    await page.mouse.move((second.l + second.r) / 2, second.b + 6, { steps: 4 });
    await page.mouse.up();
    assert.deepEqual(await selected(), [a]);
    // A band around both.
    await page.mouse.move(stage.l + 2, stage.t + 2);
    await page.mouse.down();
    await page.mouse.move(second.r + 6, second.b + 6, { steps: 4 });
    await page.mouse.up();
    assert.deepEqual((await selected()).sort(byText), [a, b].sort(byText));
    assert.equal(await page.evaluate(() => document.getElementById("slide-stage-box").dataset.selectMode), "objects", "the mode stays on");
    await page.keyboard.press("Escape");
    assert.equal(await page.evaluate(() => document.getElementById("slide-stage-box").dataset.selectMode ?? ""), "");
  }],
];
