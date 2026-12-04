import assert from "node:assert/strict";

// PD-445 in a real WebKit with real layout: 선택 창, 대/소문자 바꾸기, 사용자 지정 슬라이드 쇼 and 구역. What is measured is what the
// browser shows: a hidden object has no box, a folded section has no thumbnails, the hidden pane of a dialog takes no room.

const act = (page, name) => page.evaluate((a) => window.__EASYOFFICE_SLIDE_RUN_ACT__(a), name);
const addBox = (page, spec) => page.evaluate((s) => window.__EASYOFFICE_SLIDE_CANVAS__.addElement({ kind: "textbox", x: 100, y: 100, w: 400, h: 80, text: "hello world", ...s })?.id, spec);
const box = (page, selector) => page.evaluate((s) => {
  const el = document.querySelector(s);
  if (!el) return null;
  const r = el.getBoundingClientRect();
  return { width: r.width, height: r.height, display: getComputedStyle(el).display };
}, selector);

export const slideBatchSteps = [
  ["선택 창 shows the objects front first with a working eye: a hidden object has no box on the stage", async (page) => {
    const back = await addBox(page, { text: "뒤쪽", y: 60 });
    const front = await addBox(page, { text: "앞쪽", y: 220 });
    await act(page, "select-pane");
    await page.waitForSelector("#slide-select-dialog[open]");
    const names = await page.evaluate(() => [...document.querySelectorAll("#slide-select-list .slide-select-name")].map((n) => n.textContent));
    assert.equal(names[0], await page.evaluate((id) => document.querySelector(`#slide-select-list [data-id="${id}"] .slide-select-name`).textContent, front), "the front object is the first row");
    const row = await box(page, `#slide-select-list [data-id="${front}"]`);
    const eye = await box(page, `#slide-select-list [data-id="${front}"] .slide-select-eye svg`);
    assert.ok(row.width > 100 && eye && eye.width > 8, JSON.stringify({ row, eye }));
    assert.ok(Math.abs(row.height - (await box(page, `#slide-select-list [data-id="${back}"]`)).height) < 1, "the rows are as high as each other");
    const cardBefore = await box(page, `#slide-canvas-layer [data-element-id="${front}"]`);
    assert.ok(cardBefore.width > 50);
    await page.click(`#slide-select-list [data-id="${front}"] .slide-select-eye`);
    const cardAfter = await box(page, `#slide-canvas-layer [data-element-id="${front}"]`);
    assert.equal(cardAfter.display, "none");
    assert.equal(cardAfter.width, 0);
    await page.click(`#slide-select-list [data-id="${front}"] .slide-select-eye`);
    assert.ok((await box(page, `#slide-canvas-layer [data-element-id="${front}"]`)).width > 50, "the eye shows it again");
    await page.click("#slide-select-dialog [data-dialog-close].dialog-btn-primary");
  }],

  ["대/소문자 바꾸기 changes the letters the browser paints and keeps the object's size", async (page) => {
    const id = await addBox(page, { text: "alpha beta. gamma delta", fontSizePt: 20 });
    await page.evaluate((i) => window.__EASYOFFICE_SLIDE_CANVAS__.setSelectedIds([i]), id);
    await act(page, "text-case:upper");
    const painted = () => page.evaluate((i) => document.querySelector(`#slide-canvas-layer [data-element-id="${i}"] .slide-el-textbox`).textContent, id);
    assert.equal(await painted(), "ALPHA BETA. GAMMA DELTA");
    await act(page, "text-case:sentence");
    assert.equal(await painted(), "Alpha beta. Gamma delta");
    await act(page, "text-case:title");
    assert.equal(await painted(), "Alpha Beta. Gamma Delta");
    assert.equal(await page.evaluate((i) => window.__EASYOFFICE_SLIDE_CANVAS__.getElements().find((e) => e.id === i).fontSizePt, id), 20);
  }],

  ["구역 puts a header row among the thumbnails and a folded section takes no room", async (page) => {
    for (let i = 0; i < 2; i += 1) await page.evaluate(() => document.getElementById("btn-add-slide")?.click());
    await page.evaluate(() => document.querySelector('#slide-thumb-list .slide-thumb[data-slide-idx="1"]').click());
    await act(page, "section-add");
    await page.waitForSelector("#slide-thumb-list .slide-section-edit");
    await page.fill("#slide-thumb-list .slide-section-edit", "본론");
    await page.press("#slide-thumb-list .slide-section-edit", "Enter");
    const heads = await page.evaluate(() => [...document.querySelectorAll("#slide-thumb-list .slide-section-head")].map((h) => [h.querySelector(".slide-section-name").textContent, h.getBoundingClientRect().height]));
    assert.equal(heads.length, 2);
    assert.equal(heads[1][0], "본론");
    assert.ok(heads[0][1] > 12 && heads[1][1] > 12, "the header rows are drawn");
    const order = await page.evaluate(() => [...document.querySelectorAll("#slide-thumb-list > *")].map((n) => (n.classList.contains("slide-section-head") ? "H" : "T")).join(""));
    assert.match(order, /^HT+HT+$/);
    const visibleThumbs = () => page.evaluate(() => [...document.querySelectorAll("#slide-thumb-list .slide-thumb")].filter((t) => t.getBoundingClientRect().height > 0).length);
    const all = await visibleThumbs();
    await page.click("#slide-thumb-list .slide-section-head:nth-of-type(1) .slide-section-toggle");
    const folded = await visibleThumbs();
    assert.ok(folded < all, `a folded section hides its thumbnails: ${all} -> ${folded}`);
    await act(page, "section-expand");
    assert.equal(await visibleThumbs(), all);
  }],

  ["사용자 지정 쇼 swaps the list pane for the editor and the hidden pane takes no room", async (page) => {
    await act(page, "custom-shows");
    await page.waitForSelector("#slide-shows-dialog[open]");
    assert.ok((await box(page, "#slide-shows-list-pane")).height > 20);
    await page.click("#btn-slide-shows-new");
    assert.equal((await box(page, "#slide-shows-list-pane")).display, "none");
    const editor = await box(page, "#slide-shows-edit-pane");
    assert.ok(editor.height > 80 && editor.width > 200, JSON.stringify(editor));
    await page.click("#slide-shows-source li:nth-child(1)");
    await page.click("#btn-slide-shows-add");
    await page.click("#btn-slide-shows-ok");
    assert.equal((await box(page, "#slide-shows-edit-pane")).display, "none");
    const items = await page.evaluate(() => [...document.querySelectorAll("#slide-shows-list li")].map((li) => li.textContent));
    assert.equal(items.length, 1);
    await page.click("#btn-slide-shows-play");
    await page.waitForSelector("#slide-show-overlay:not([hidden])");
    assert.equal(await page.evaluate(() => document.getElementById("slide-show-counter").textContent), "1 / 1");
    await page.keyboard.press("Escape");
  }],
];
