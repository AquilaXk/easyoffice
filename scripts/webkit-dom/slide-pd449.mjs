import assert from "node:assert/strict";

// PD-449 in a real WebKit with real layout: 텍스트 방향·텍스트 맞춤 (where the browser puts the text in its box), 컬러/회색조 (the
// filter the browser computes), 메모 표시 (the dialog list takes room), the new layouts and 다시 그룹.

const act = (page, name) => page.evaluate((a) => window.__EASYOFFICE_SLIDE_RUN_ACT__(a), name);
const addBox = (page, spec) => page.evaluate((s) => window.__EASYOFFICE_SLIDE_CANVAS__.addElement({ kind: "textbox", x: 100, y: 100, w: 400, h: 200, text: "hello world", ...s })?.id, spec);
const select = (page, ids) => page.evaluate((list) => window.__EASYOFFICE_SLIDE_CANVAS__.setSelectedIds(list), ids);

// The box of the card's text and the box the text itself takes (a range over its contents), both on the page.
const rects = (page, id) => page.evaluate((i) => {
  const node = document.querySelector(`#slide-canvas-layer [data-element-id="${i}"] .slide-el-textbox`);
  const range = document.createRange();
  range.selectNodeContents(node);
  const box = node.getBoundingClientRect();
  const text = range.getBoundingClientRect();
  return { box: { l: box.left, t: box.top, r: box.right, b: box.bottom }, text: { l: text.left, t: text.top, r: text.right, b: text.bottom }, writingMode: getComputedStyle(node).writingMode };
}, id);

const near = (a, b, what) => assert.ok(Math.abs(a - b) <= 3, `${what}: ${a} is not near ${b}`);

export const slidePd449Steps = [
  ["텍스트 맞춤 puts the text at the top, the middle or the bottom of its box in the browser's layout", async (page) => {
    const id = await addBox(page, {});
    await select(page, [id]);
    await act(page, "text-anchor:top");
    let r = await rects(page, id);
    near(r.text.t, r.box.t, "top: text top at box top");
    await act(page, "text-anchor:middle");
    r = await rects(page, id);
    near((r.text.t + r.text.b) / 2, (r.box.t + r.box.b) / 2, "middle: centers match");
    await act(page, "text-anchor:bottom");
    r = await rects(page, id);
    near(r.text.b, r.box.b, "bottom: text bottom at box bottom");
    assert.ok(r.text.t > r.box.t + 40, "the text left the top of the box");
  }],

  ["텍스트 방향 turns the text in the browser: 90° runs down from the right, 270° up from the left, and 가로 takes it back", async (page) => {
    const id = await addBox(page, { text: "세로 글" });
    await select(page, [id]);
    await act(page, "text-anchor:top");
    await act(page, "text-dir:rotate90");
    let r = await rects(page, id);
    assert.equal(r.writingMode, "vertical-rl");
    assert.ok(r.text.b - r.text.t > r.text.r - r.text.l, "the line runs down");
    near(r.text.r, r.box.r, "90°: the first line is at the right edge");
    await act(page, "text-dir:rotate270");
    r = await rects(page, id);
    assert.ok(r.text.b - r.text.t > r.text.r - r.text.l, "the line still runs along the height");
    near(r.text.l, r.box.l, "270°: the first line is at the left edge");
    await act(page, "text-dir:stacked");
    r = await rects(page, id);
    assert.ok(r.text.b - r.text.t > 3 * (r.text.r - r.text.l) / 2, "the letters stand one above the other");
    await act(page, "text-dir:horz");
    r = await rects(page, id);
    assert.equal(r.writingMode, "horizontal-tb");
    assert.ok(r.text.r - r.text.l > r.text.b - r.text.t, "the line runs across again");
  }],

  ["컬러/회색조 puts a gray filter on the slide and takes it off again", async (page) => {
    const filter = () => page.evaluate(() => getComputedStyle(document.querySelector("#pane-slide .slide-stage")).filter);
    assert.equal(await filter(), "none");
    await act(page, "view-color:grayscale");
    assert.match(await filter(), /grayscale\(1\)/);
    await act(page, "view-color:bw");
    assert.match(await filter(), /grayscale\(1\).*contrast\(10\)|contrast\(10\).*grayscale\(1\)/);
    await act(page, "view-color:color");
    assert.equal(await filter(), "none");
  }],

  ["메모 표시 lists the comments of the slide in a dialog and 이전·다음 go to the comment's slide", async (page) => {
    await page.evaluate(() => document.getElementById("btn-add-slide")?.click());
    await page.evaluate(() => {
      const deck = window.__EASYOFFICE_OFFICE_PRINT__.slideDeckState;
      deck[0].comments = [{ author: "김하나", text: "첫째 메모", date: "2026-12-04T10:30:00" }];
      deck[deck.length - 1].comments = [{ author: "이둘", text: "마지막 메모", date: "" }, { author: "이둘", text: "또 하나", date: "" }];
      document.querySelector('#slide-thumb-list .slide-thumb[data-slide-idx="0"]').click();
    });
    const active = () => page.evaluate(() => [...document.querySelectorAll("#slide-thumb-list .slide-thumb")].findIndex((b) => b.classList.contains("active")));
    await act(page, "comment-next");
    assert.equal(await active(), 0);
    await act(page, "comment-next");
    assert.equal(await active(), (await page.evaluate(() => window.__EASYOFFICE_OFFICE_PRINT__.slideDeckState.length)) - 1);
    await act(page, "comments-show");
    await page.waitForSelector("#slide-comments-dialog[open]");
    const rows = await page.evaluate(() => [...document.querySelectorAll("#slide-comments-list li")].map((li) => ({ h: li.getBoundingClientRect().height, text: li.textContent, selected: li.getAttribute("aria-selected") })));
    assert.equal(rows.length, 2);
    assert.ok(rows.every((r) => r.h > 20), JSON.stringify(rows));
    assert.deepEqual(rows.map((r) => r.selected), ["true", "false"]);
    assert.match(rows[0].text, /이둘.*마지막 메모/);
    await page.click("#btn-slide-comment-next");
    assert.equal(await page.evaluate(() => document.querySelector("#slide-comments-list li[aria-selected=true]").textContent.includes("또 하나")), true);
    await page.click("#btn-slide-comment-delete");
    assert.equal(await page.evaluate(() => document.querySelectorAll("#slide-comments-list li").length), 1);
    await page.click("#slide-comments-dialog [data-dialog-close].dialog-btn-primary");
    assert.equal(await page.evaluate(() => document.querySelector('[data-slide-act="comments-show"]').getAttribute("aria-checked")), "false");
  }],

  ["the new layouts are chosen from the 슬라이드 menu and 다시 그룹 ties the objects again", async (page) => {
    for (const key of ["comparison", "titleOnly", "contentWithCaption", "pictureWithCaption"]) {
      await page.evaluate((k) => document.querySelector(`#menu-bar [data-slide-act="set-layout:${k}"]`).click(), key);
      assert.equal(await page.evaluate(() => document.getElementById("slide-stage-box").dataset.layout), key);
      assert.equal(await page.evaluate(() => document.getElementById("slide-layout-select").value), key);
    }
    const a = await addBox(page, { x: 20, y: 20, w: 100, h: 40 });
    const b = await addBox(page, { x: 200, y: 20, w: 100, h: 40 });
    const groups = () => page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.currentSlide().groups?.length ?? 0);
    await select(page, [a, b]);
    await act(page, "group");
    assert.equal(await groups(), 1);
    await act(page, "ungroup");
    assert.equal(await groups(), 0);
    await select(page, [b]);
    await act(page, "regroup");
    assert.equal(await groups(), 1);
  }],
];
