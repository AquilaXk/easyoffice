// Real WebKit DOM checks for sheet object selection, Selection Pane, arrangement, and shape
// gradient/rotation/grouping (PD-468).
import assert from "node:assert/strict";

const sheetAct = (page, act) =>
  page.evaluate((a) => {
    const el = document.querySelector(`[data-sheet-act="${a}"]`);
    if (!el) throw new Error(`missing [data-sheet-act="${a}"]`);
    el.click();
  }, act);

export const sheetPd468Steps = [
  ["개체 선택: marquee band draws above shapes with crosshair cursor, encloses shapes, and Esc leaves mode (PD-468)", async (page) => {
    await page.evaluate(() => {
      const layout = window.__EASYOFFICE_SHEET_LAYOUT__;
      const mk = (id, leftPx, topPx) => ({
        id,
        name: "도형 " + id,
        kind: "roundRect",
        text: id,
        fill: "#D9E1F2",
        gradient: { from: "#2563EB", to: "#93C5FD", angleDeg: 90 },
        stroke: "#4472C4",
        strokeWidthPt: 1.25,
        textColor: "#1F2937",
        fontSizePt: 11,
        bold: false,
        italic: false,
        anchor: {
          fromCol: Math.floor(leftPx / 72),
          fromRow: Math.floor(topPx / 22),
          colOffEmu: 0,
          rowOffEmu: 0,
          toCol: Math.floor((leftPx + 100) / 72),
          toRow: Math.floor((topPx + 44) / 22),
          toColOffEmu: 0,
          toRowOffEmu: 0,
          leftPx,
          topPx,
          widthPx: 100,
          heightPx: 44,
          editAs: "twoCell",
        },
      });
      layout.setShapes("Sheet1", [mk("s1", 72, 44), mk("s2", 288, 154)]);
    });
    await page.waitForSelector('#sheet-shape-layer [data-shape-id="s2"]');

    await sheetAct(page, "select-objects");
    const modeInfo = await page.evaluate(() => {
      const vp = document.getElementById("sheet-viewport");
      return { mode: vp.dataset.selectMode, cursor: getComputedStyle(vp).cursor };
    });
    assert.equal(modeInfo.mode, "objects");
    assert.equal(modeInfo.cursor, "crosshair");

    const box = (sel) =>
      page.evaluate((s) => {
        const r = document.querySelector(s).getBoundingClientRect();
        return { l: r.left, t: r.top, r: r.right, b: r.bottom };
      }, sel);
    const first = await box('#sheet-shape-layer [data-shape-id="s1"]');
    const second = await box('#sheet-shape-layer [data-shape-id="s2"]');

    // Drag marquee enclosing only s1
    await page.mouse.move(first.l - 12, first.t - 12);
    await page.mouse.down();
    await page.mouse.move(first.r + 12, first.b + 12, { steps: 4 });
    const marquee = await page.evaluate(() => {
      const m = document.querySelector(".sheet-marquee");
      const card = document.querySelector('#sheet-shape-layer [data-shape-id="s1"]');
      return m ? { z: Number(getComputedStyle(m).zIndex), cardZ: Number(getComputedStyle(card).zIndex) } : null;
    });
    assert.ok(marquee && marquee.z > marquee.cardZ, `marquee must paint above cards: ${JSON.stringify(marquee)}`);
    await page.mouse.up();

    assert.deepEqual(
      await page.evaluate(() => window.__EASYOFFICE_SHEET_OBJECT_ARRANGE__.getSelectedIds()),
      ["s1"],
    );

    // Drag marquee enclosing both s1 and s2
    await page.mouse.move(first.l - 12, first.t - 12);
    await page.mouse.down();
    await page.mouse.move(second.r + 12, second.b + 12, { steps: 4 });
    await page.mouse.up();
    assert.deepEqual(
      await page.evaluate(() => window.__EASYOFFICE_SHEET_OBJECT_ARRANGE__.getSelectedIds().sort((a, b) => a.localeCompare(b))),
      ["s1", "s2"],
    );

    // Esc exits select-objects mode
    await page.keyboard.press("Escape");
    assert.equal(await page.evaluate(() => document.getElementById("sheet-viewport").dataset.selectMode), undefined);
  }],

  ["서식 ▸ 정렬 and 선택 창 (Alt+F10): align, group, rotate, hide/show and one-step undo in live layout (PD-468)", async (page) => {
    await page.evaluate(() => {
      const layout = window.__EASYOFFICE_SHEET_LAYOUT__;
      const mk = (id, leftPx, topPx) => ({
        id,
        name: "도형 " + id,
        kind: "rect",
        text: id,
        fill: "#D9E1F2",
        stroke: "#4472C4",
        strokeWidthPt: 1.25,
        textColor: "#1F2937",
        fontSizePt: 11,
        bold: false,
        italic: false,
        anchor: {
          fromCol: Math.floor(leftPx / 72),
          fromRow: Math.floor(topPx / 22),
          colOffEmu: 0,
          rowOffEmu: 0,
          toCol: Math.floor((leftPx + 100) / 72),
          toRow: Math.floor((topPx + 44) / 22),
          toColOffEmu: 0,
          toRowOffEmu: 0,
          leftPx,
          topPx,
          widthPx: 100,
          heightPx: 44,
          editAs: "twoCell",
        },
      });
      layout.setShapes("Sheet1", [mk("a1", 40, 22), mk("a2", 240, 110)]);
      window.__EASYOFFICE_SHEET_OBJECT_ARRANGE__.setSelectedIds(["a1", "a2"]);
    });
    await page.waitForSelector('#sheet-shape-layer [data-shape-id="a2"]');

    await sheetAct(page, "obj-align-left");
    await page.waitForFunction(() => {
      const sh = window.__EASYOFFICE_SHEET_LAYOUT__.shapesOf("Sheet1");
      return sh.length === 2 && sh[0].anchor.leftPx === sh[1].anchor.leftPx;
    });

    await sheetAct(page, "obj-group");
    await page.waitForFunction(() => (window.__EASYOFFICE_SHEET_LAYOUT__.objectArrangeOf("Sheet1")?.groups || []).length === 1);

    await sheetAct(page, "obj-rotate-right");
    await page.waitForFunction(() => {
      const card = document.querySelector('#sheet-shape-layer [data-shape-id="a1"]');
      return card && /rotate\(90deg\)/.test(card.style.transform);
    });

    // Alt+F10 opens Selection Pane; eye button hides a2; Ctrl/Meta+Z restores in 1 step
    await page.keyboard.press("Alt+F10");
    await page.waitForSelector("#sheet-select-dialog[open]");
    await page.click('#sheet-select-list [data-eye="a2"]');
    await page.waitForFunction(() => !document.querySelector('#sheet-shape-layer [data-shape-id="a2"]'));

    await page.click('#sheet-select-dialog [data-dialog-close]');
    await page.waitForFunction(() => !document.getElementById("sheet-select-dialog").open);
    await page.evaluate(() => window.__EASYOFFICE_NATIVE_MENU__("edit:undo"));
    await page.waitForSelector('#sheet-shape-layer [data-shape-id="a2"]');
  }],
];
