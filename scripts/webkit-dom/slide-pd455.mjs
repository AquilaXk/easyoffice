import assert from "node:assert/strict";

// PD-455 in a real WebKit: the new animation effects play in the slide show (the browser computes a mask or a clip while one runs and
// the object is whole when it has played), a real click and a real pointer coming over an object take the show to a slide, and 노트 마스터
// shows its tab.

const act = (page, name) => page.evaluate((a) => window.__EASYOFFICE_SLIDE_RUN_ACT__(a), name);
const deck = (page) => page.evaluate(() => window.__EASYOFFICE_OFFICE_PRINT__.slideDeckState.length);
const counter = (page) => page.evaluate(() => document.getElementById("slide-show-counter").textContent);

/** Puts one object with `anims` on the first slide, adds two slides when the deck has one, and starts the show from the first. */
async function startShowWith(page, element, anims) {
  if ((await deck(page)) < 3) {
    for (let i = (await deck(page)); i < 3; i += 1) await page.evaluate(() => document.getElementById("btn-add-slide")?.click());
  }
  await page.evaluate(() => document.querySelector('#slide-thumb-list .slide-thumb[data-slide-idx="0"]').click());
  await page.waitForFunction(() => document.querySelector('#slide-thumb-list .slide-thumb[data-slide-idx="0"]').classList.contains("active"));
  const id = await page.evaluate((spec) => {
    const canvas = window.__EASYOFFICE_SLIDE_CANVAS__;
    for (const el of canvas.getElements().map((e) => e.id)) canvas.deleteElement(el);
    return canvas.addElement({ kind: "shape", shapeType: "rect", x: 200, y: 150, w: 360, h: 200, text: "효과", fill: "2563EB", ...spec })?.id;
  }, element);
  await page.evaluate(([target, list]) => {
    window.__EASYOFFICE_OFFICE_PRINT__.slideDeckState[0].anims = list.map((a) => ({ target, start: "onClick", durationMs: 800, delayMs: 0, direction: "bottom", option: 0, ...a }));
  }, [id, anims]);
  await page.evaluate(() => document.getElementById("btn-slide-show").click());
  await page.waitForSelector("#slide-show-overlay:not([hidden]) #slide-show-frame");
  return id;
}

async function endShow(page) {
  await page.keyboard.press("Escape");
  await page.waitForFunction(() => document.getElementById("slide-show-overlay").hidden);
}

/** The running animation of the card, held half way: what the browser computes for the mask and the clip, and the card's visibility. */
const midWay = (page, id) => page.evaluate((i) => {
  const card = document.querySelector(`#slide-show-frame [data-element-id="${i}"]`);
  const anim = card.getAnimations()[0];
  if (!anim) return { running: false };
  anim.pause();
  anim.currentTime = anim.effect.getComputedTiming().activeDuration * 0.5;
  const s = getComputedStyle(card);
  return { running: true, mask: s.webkitMaskImage || s.maskImage || "", clip: s.clipPath, transform: s.transform, opacity: s.opacity, outline: s.outlineStyle + " " + s.outlineWidth };
}, id);

const whole = (page, id) => page.evaluate((i) => {
  const card = document.querySelector(`#slide-show-frame [data-element-id="${i}"]`);
  card.getAnimations().forEach((a) => a.finish());
  const r = card.getBoundingClientRect();
  return { visibility: getComputedStyle(card).visibility, width: r.width, height: r.height };
}, id);

export const slidePd455Steps = [
  ["the entrance effects 도형, 바퀴, 분할 and 올라오기 play in the show: a mask or a clip or a shift while they run, the whole object after", async (page) => {
    const cases = [
      [{ class: "entrance", effect: "shape", option: 0 }, (m) => /radial-gradient/.test(m.mask)],
      [{ class: "entrance", effect: "shape", option: 1 }, (m) => /polygon/.test(m.clip)],
      [{ class: "entrance", effect: "shape", option: 2 }, (m) => /polygon/.test(m.clip)],
      [{ class: "entrance", effect: "shape", option: 3 }, (m) => /polygon/.test(m.clip)],
      [{ class: "entrance", effect: "wheel", option: 4 }, (m) => /conic-gradient/.test(m.mask)],
      [{ class: "entrance", effect: "split", option: 2 }, (m) => /linear-gradient/.test(m.mask)],
      [{ class: "entrance", effect: "split", option: 0 }, (m) => /linear-gradient/.test(m.mask)],
      [{ class: "entrance", effect: "float" }, (m) => Number(m.opacity) < 1 && Number(m.opacity) > 0],
    ];
    for (const [anim, seen] of cases) {
      const id = await startShowWith(page, {}, [anim]);
      const before = await page.evaluate((i) => getComputedStyle(document.querySelector(`#slide-show-frame [data-element-id="${i}"]`)).visibility, id);
      assert.equal(before, "hidden", `${anim.effect}: an entrance object starts hidden`);
      await page.keyboard.press("ArrowRight");
      const m = await midWay(page, id);
      assert.ok(m.running && seen(m), `${anim.effect} ${anim.option}: ${JSON.stringify(m)}`);
      const w = await whole(page, id);
      assert.equal(w.visibility, "visible");
      assert.ok(w.width > 100 && w.height > 50, JSON.stringify(w));
      await endShow(page);
    }
  }],

  ["the exit effects take the object away and the emphasis effects 펄스, 흔들기 and 색 윤곽선 leave it where it was", async (page) => {
    let id = await startShowWith(page, {}, [{ class: "exit", effect: "wheel", option: 4 }]);
    await page.keyboard.press("ArrowRight");
    const m = await midWay(page, id);
    assert.ok(m.running && /conic-gradient/.test(m.mask), JSON.stringify(m));
    await page.evaluate((i) => document.querySelector(`#slide-show-frame [data-element-id="${i}"]`).getAnimations().forEach((a) => a.finish()), id);
    await page.waitForFunction((i) => getComputedStyle(document.querySelector(`#slide-show-frame [data-element-id="${i}"]`)).visibility === "hidden", id);
    await endShow(page);
    for (const effect of ["pulse", "teeter", "lineColor"]) {
      id = await startShowWith(page, {}, [{ class: "emphasis", effect }]);
      const before = await page.evaluate((i) => document.querySelector(`#slide-show-frame [data-element-id="${i}"]`).getBoundingClientRect().width, id);
      await page.keyboard.press("ArrowRight");
      const running = await page.evaluate((i) => document.querySelector(`#slide-show-frame [data-element-id="${i}"]`).getAnimations().length, id);
      assert.ok(running > 0, `${effect} runs`);
      const w = await whole(page, id);
      assert.equal(w.visibility, "visible");
      assert.ok(Math.abs(w.width - before) < 2, `${effect}: the object is where it was (${before} -> ${w.width})`);
      await endShow(page);
    }
  }],

  ["a real click and the real pointer coming over an object take the show to a slide", async (page) => {
    const id = await startShowWith(page, { actionClick: "last" }, []);
    assert.equal(await counter(page), "1 / 3");
    await page.click(`#slide-show-frame [data-element-id="${id}"]`);
    assert.equal(await counter(page), "3 / 3", "a click takes the show to the last slide");
    await endShow(page);
    const hover = await startShowWith(page, { actionHover: "slide:2" }, []);
    // The pointer is still where the click was, over the new object: the browser reports its enter some time after the show opened (the
    // older WebKit of the macOS runners within a few hundred ms), and that is no reason to jump. A quiet period is the thing to check.
    await page.waitForTimeout(600);
    assert.equal(await counter(page), "1 / 3");
    const box = await page.locator(`#slide-show-frame [data-element-id="${hover}"]`).boundingBox();
    // The pointer is over the object from the click before: it has to leave it and come over it again.
    await page.mouse.move(2, 2);
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    assert.equal(await counter(page), "2 / 3", "the pointer coming over takes the show to slide 2");
    await endShow(page);
    const plain = await startShowWith(page, {}, []);
    const spot = await page.locator(`#slide-show-frame [data-element-id="${plain}"]`).boundingBox();
    await page.mouse.click(spot.x + spot.width / 2, spot.y + spot.height / 2);
    assert.equal(await counter(page), "2 / 3", "an object without action leaves the click to the show, which moves on");
    await endShow(page);
  }],

  ["a pointer that stays over an object after a hover jump does not take the show on again until it has come over an object anew", async (page) => {
    const id = await startShowWith(page, { actionHover: "next" }, []);
    await endShow(page);
    // The second slide has an object in the same place with the same hover jump: the stationary pointer is over it as the slide comes.
    await page.evaluate((i) => {
      const slides = window.__EASYOFFICE_OFFICE_PRINT__.slideDeckState;
      const first = slides[0].elements.find((e) => e.id === i);
      slides[1].elements = [{ ...structuredClone(first), id: "chain-b" }];
    }, id);
    await page.evaluate(() => document.getElementById("btn-slide-show").click());
    await page.waitForSelector("#slide-show-overlay:not([hidden]) #slide-show-frame");
    const box = await page.locator(`#slide-show-frame [data-element-id="${id}"]`).boundingBox();
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    assert.equal(await counter(page), "2 / 3");
    await page.mouse.move(box.x + box.width / 2 + 3, box.y + box.height / 2 + 3);
    await page.waitForTimeout(300);
    assert.equal(await counter(page), "2 / 3", "the pointer was over the object already: no second jump");
    await endShow(page);
  }],

  ["동작 and 노트 마스터 open dialogs that have the room of their tabs", async (page) => {
    await page.evaluate(() => document.querySelector('#slide-thumb-list .slide-thumb[data-slide-idx="0"]').click());
    const id = await page.evaluate(() => window.__EASYOFFICE_SLIDE_CANVAS__.addElement({ kind: "textbox", x: 100, y: 100, w: 300, h: 80, text: "동작" })?.id);
    await page.evaluate((i) => window.__EASYOFFICE_SLIDE_CANVAS__.setSelectedIds([i]), id);
    await act(page, "action-dialog");
    await page.waitForSelector("#slide-action-dialog[open]");
    const tabs = await page.evaluate(() => [...document.querySelectorAll("#slide-action-dialog [data-sa-tab]")].map((t) => [t.textContent, t.getBoundingClientRect().width]));
    assert.deepEqual(tabs.map((t) => t[0]), ["마우스 클릭", "마우스 위로"]);
    assert.ok(tabs.every((t) => t[1] > 40), JSON.stringify(tabs));
    await page.click('#slide-action-dialog [data-sa-tab="hover"]');
    assert.equal(await page.evaluate(() => document.querySelector('#slide-action-dialog [data-sa-tab="hover"]').getAttribute("aria-selected")), "true");
    await page.click("#slide-action-dialog [data-dialog-close]:not(.dialog-close)");
    await act(page, "notes-master");
    await page.waitForSelector("#slide-footer-dialog[open]");
    const panes = await page.evaluate(() => ["slide", "handout"].map((p) => document.getElementById("slide-footer-pane-" + p).getBoundingClientRect().height));
    assert.equal(panes[0], 0, "the slide tab takes no room");
    assert.ok(panes[1] > 60, `the 메모 및 유인물 tab is drawn: ${panes}`);
    await page.click("#slide-footer-dialog [data-dialog-close]:not(.dialog-close)");
  }],
];
