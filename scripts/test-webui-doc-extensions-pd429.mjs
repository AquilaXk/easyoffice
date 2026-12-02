import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";

test("PD-429 DOC text effects dialog, scaleX character scaling, and save-payload roundtrip", async () => {
  const { document, host } = await createWorkspaceHarness({ search: "?module=DOC&win=w-pd429-fx" });
  await flushAsyncTurns(10);
  const editor = document.getElementById("doc-editor");
  const runs = host.__EASYOFFICE_DOC_RUNS__;
  const p = document.createElement("p");
  const txt = document.createTextNode("효과문장");
  p.appendChild(txt);
  editor.replaceChildren(p);

  const range = { startContainer: txt, startOffset: 0, endContainer: txt, endOffset: 4 };
  runs.applyFormat(editor, range, {
    scale: 150,
    tfill: "1E88E5",
    toutline: "D32F2F",
    toutlinew: 6,
    tshadow: true,
    tglow: "FFC107",
    treflect: true,
  });
  const span = editor.querySelector(".eo-run");
  assert.ok(span);
  assert.equal(span.style.display, "inline-block");
  assert.equal(span.style.transform, "scaleX(1.5)");
  assert.equal(span.style.webkitTextFillColor, "#1E88E5");
  assert.equal(span.style.webkitTextStroke, "1.5pt #D32F2F");
  assert.match(span.style.textShadow, /#FFC107/);

  const blocks = host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(editor);
  const runJson = blocks[0].runs[0];
  assert.equal(runJson.scalePercent, 150);
  assert.equal(runJson.textFillColor, "1E88E5");
  assert.equal(runJson.textOutlineColor, "D32F2F");
  assert.equal(runJson.textOutlineWidthQpt, 6);
  assert.equal(runJson.textShadow, true);
  assert.equal(runJson.textGlowColor, "FFC107");
  assert.equal(runJson.textReflection, true);

  // Dialog button enabled and opens #doc-textfx-dialog
  assert.equal(document.getElementById("btn-doc-font-effects").hasAttribute("data-pending"), false);
  assert.ok(document.getElementById("doc-textfx-dialog"));
});

test("PD-429 symbol dialog font and subset selectors switch glyphs dynamically", async () => {
  const { document } = await createWorkspaceHarness({ search: "?module=DOC&win=w-pd429-sym" });
  await flushAsyncTurns(10);
  document.querySelector('.md-item[data-studio-menu-cmd="mod-symbol"]')?.click();
  await flushAsyncTurns(6);
  const fontSel = document.getElementById("symbol-font-select");
  const subSel = document.getElementById("symbol-subset-select");
  assert.ok(fontSel && subSel);
  assert.ok(fontSel.children.length >= 4);
  assert.ok(subSel.children.length >= 8);

  fontSel.value = "Georgia";
  fontSel.dispatchEvent({ type: "change", target: fontSel });
  assert.match(document.getElementById("symbol-picker-grid").style.fontFamily, /Georgia/);

  subSel.value = "greek";
  subSel.dispatchEvent({ type: "change", target: subSel });
  const chars = [...document.querySelectorAll("#symbol-picker-grid .symbol-cell")].map((b) => b.dataset.symbolChar);
  assert.ok(chars.includes("Ω") && chars.includes("π"), "greek subset rendered");

  subSel.value = "box";
  subSel.dispatchEvent({ type: "change", target: subSel });
  const boxChars = [...document.querySelectorAll("#symbol-picker-grid .symbol-cell")].map((b) => b.dataset.symbolChar);
  assert.ok(boxChars.includes("┌") && boxChars.includes("═"), "box drawing subset rendered");
});

test("PD-429 floating image offsets, table-cell image layout save, and asymmetric/per-section columns", async () => {
  const { document, host } = await createWorkspaceHarness({ search: "?module=DOC&win=w-pd429-img-col" });
  await flushAsyncTurns(10);
  const M = host.__EASYOFFICE_DOC_WORD_MODEL__;
  const utils = host.__EASYOFFICE_SHEET_UTILS__;
  const editor = document.getElementById("doc-editor");

  // 1. Table-cell image preserves wrap, crop, rotation, posXEmu/posYEmu in save-payload
  const imgId = utils.registerDocImage("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=", "png");
  const tbl = document.createElement("table");
  const tr = document.createElement("tr");
  const td = document.createElement("td");
  const img = document.createElement("img");
  img.dataset.eoImageId = imgId;
  img.dataset.eoImageWidthEmu = "914400";
  img.dataset.eoImageHeightEmu = "914400";
  host.__EASYOFFICE_DOC_WORD_IMAGE__.applyLayout(img, {
    wrap: "square",
    crop: { left: 5000, top: 0, right: 5000, bottom: 0 },
    rotation: 90,
    posXEmu: 190500,
    posYEmu: -95250,
  });
  td.appendChild(img);
  tr.appendChild(td);
  tbl.appendChild(tr);
  editor.replaceChildren(tbl);

  const blocks = host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(editor);
  const savedCellImg = blocks[0].cellImages[0];
  assert.equal(savedCellImg.wrap, "square");
  assert.equal(savedCellImg.rotation, 90);
  assert.equal(savedCellImg.posXEmu, 190500);
  assert.equal(savedCellImg.posYEmu, -95250);
  assert.deepEqual(savedCellImg.crop, { left: 5000, top: 0, right: 5000, bottom: 0 });
  assert.equal(img.style.marginLeft, "20px");
  assert.equal(img.style.marginTop, "-10px");

  // 2. Asymmetric column visual CSS + per-section columns dialog
  const p1 = document.createElement("p");
  p1.textContent = "첫 구역";
  p1.dataset.eoSectionBreak = "continuous";
  const p2 = document.createElement("p");
  p2.textContent = "둘째 구역";
  editor.replaceChildren(p1, p2);

  document.querySelector('.md-item[data-kinds="DOC"][data-studio-menu-cmd="layout-columns"]')?.click();
  await flushAsyncTurns(4);
  document.getElementById("doc-col-count").value = "2";
  document.getElementById("doc-col-narrow").value = "first";
  document.getElementById("doc-col-w1").value = "55";
  document.getElementById("doc-col-w2").value = "110";
  document.getElementById("doc-col-apply-to").value = "whole";
  document.getElementById("btn-doc-col-ok").click();
  await flushAsyncTurns(4);
  assert.equal(editor.dataset.eoColNarrow, "first");
  assert.equal(editor.style.getPropertyValue("--col-w1"), "55fr");
  assert.equal(editor.style.getPropertyValue("--col-w2"), "110fr");

  // Per-section apply targets only the current section's blocks
  document.querySelector('.md-item[data-kinds="DOC"][data-studio-menu-cmd="layout-columns"]')?.click();
  await flushAsyncTurns(4);
  document.getElementById("doc-col-count").value = "3";
  document.getElementById("doc-col-apply-to").value = "section";
  document.getElementById("btn-doc-col-ok").click();
  await flushAsyncTurns(4);
  assert.equal(p1.dataset.eoCols, "3,1,720");
  assert.equal(p2.dataset.eoCols, undefined);
  const secBlocks = host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(editor);
  assert.deepEqual(secBlocks[0].columns, { count: 3, equal: true, gapTwips: 720 });
  assert.equal(secBlocks[1].columns, undefined);
  assert.ok(M.MAX_POS_EMU === 20000000);
});
