import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";

const PNG_1X1 =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
const WAV_44 = Uint8Array.from([
  82, 73, 70, 70, 36, 0, 0, 0, 87, 65, 86, 69, 102, 109, 116, 32, 16, 0, 0, 0, 1, 0, 1, 0,
  68, 172, 0, 0, 136, 88, 1, 0, 2, 0, 16, 0, 100, 97, 116, 97, 0, 0, 0, 0,
]);

test("PD-427: slide master defaults/elements, theme fonts, fills, runs/paras, media opts, anim sound, outline levels, chart edit, splitUnmerged, size-fit", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-pd427" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);

  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  const runAct = h.host.__EASYOFFICE_SLIDE_RUN_ACT__;
  const codec = h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  const parity = h.host.__EASYOFFICE_SLIDE_PARITY__;
  const tableSpan = h.host.__EASYOFFICE_SLIDE_TABLE_SPAN__;
  const $ = (id) => h.document.getElementById(id);

  // 1. Master layout defaults + master elements + stage master layer
  canvas.dialogs.openLayoutDialog();
  $("slide-master-title-sz").value = "38";
  $("slide-master-title-color").value = "#123456";
  $("slide-master-body-sz").value = "22";
  $("slide-master-el-text").value = "회사 로고 머리글";
  h.userClick($("btn-slide-master-add-text"));
  $("slide-master-el-text").value = "바닥 배너";
  h.userClick($("btn-slide-master-add-shape"));
  h.userClick($("btn-slide-layout-ok"));
  await flushAsyncTurns(4);

  const slide0 = canvas.currentSlide();
  assert.equal(slide0.masterDefaults?.titleSizePt, 38);
  assert.equal(slide0.masterDefaults?.titleColor, "123456");
  assert.equal(slide0.masterElements?.length, 2);
  const masterLayer = h.document.querySelector("#slide-stage-box > .slide-master-layer");
  assert.ok(masterLayer, "stage must render master layer");
  assert.equal(masterLayer.children.length, 2);

  // 2. Theme font scheme via color scheme dialog
  runAct("color-scheme");
  $("slide-colors-fonts").value = "2"; // 본고딕
  h.userClick($("btn-slide-colors-ok"));
  await flushAsyncTurns(4);
  assert.equal(slide0.fontScheme?.majorEa, "Noto Sans KR");

  // 3. Shape gradient fill + WordArt gradient & 3D extrusion
  const sh = canvas.addElement({ kind: "shape", x: 60, y: 80, w: 240, h: 100, text: "첫 줄\n둘째 줄" });
  runAct("format-shape");
  $("slide-fmt-fill-mode").value = "gradient";
  $("slide-fmt-grad-from").value = "#2563eb";
  $("slide-fmt-grad-to").value = "#7c3aed";
  $("slide-fmt-grad-angle").value = "135";
  h.userClick($("btn-slide-fmt-ok"));
  assert.equal(sh.fillExt?.kind, "gradient");
  assert.equal(sh.fillExt?.angleDeg, 135);

  runAct("text-effects");
  $("slide-wa-fill-mode").value = "gradient";
  $("slide-wa-grad-from").value = "#ff0000";
  $("slide-wa-grad-to").value = "#0000ff";
  $("slide-wa-extrusion").value = "12";
  h.userClick($("btn-slide-wa-ok"));
  assert.equal(sh.wordArt?.fill?.kind, "gradient");
  assert.equal(sh.wordArt?.extrusionPt, 12);

  // 4. Per-run character formatting & per-paragraph formatting + outline level
  sh._eoRunSelection = [0, 3];
  runAct("font-dialog");
  $("doc-font-color").value = "#dc2626";
  $("doc-font-color").dispatchEvent({ type: "input", target: $("doc-font-color") });
  $("doc-font-color").dispatchEvent({ type: "change", target: $("doc-font-color") });
  h.userClick($("btn-doc-font-apply"));
  assert.ok(Array.isArray(sh.paragraphs) && sh.paragraphs.length === 2);
  assert.equal(sh.paragraphs[0].runs[0].color, "DC2626");

  sh._eoParaIdx = 1;
  runAct("format-para");
  $("slide-para-target").value = "1";
  $("slide-para-level").value = "2";
  $("slide-para-align").value = "right";
  h.userClick($("btn-slide-para-ok"));
  assert.equal(sh.paragraphs[1].level, 2);
  assert.equal(sh.paragraphs[1].align, "right");

  // 5. Chart editing after insert via context menu `edit-object`
  const chart = canvas.addElement({
    kind: "chart", x: 400, y: 120, w: 320, h: 180, chartType: "column",
    title: "원래 차트", categories: ["A", "B"], series: [{ name: "S1", values: [10, 20] }],
  });
  h.host.__EASYOFFICE_SLIDE_CONTEXT_MENU__.runCanvasAction("edit-object");
  assert.equal($("slide-chart-dialog").open, true, "edit-object must open chart dialog");
  $("slide-chart-heading").value = "수정된 차트";
  $("slide-chart-type").value = "line";
  h.userClick($("btn-slide-chart-ok"));
  assert.equal(chart.title, "수정된 차트");
  assert.equal(chart.chartType, "line");

  // 6. Media playback options & trim
  const mediaId = h.host.__EASYOFFICE_SLIDE_MEDIA__.register(WAV_44, "wav");
  assert.ok(mediaId);
  const mediaEl = canvas.addElement({
    kind: "image", x: 100, y: 300, w: 120, h: 100, mime: "image/png", data: PNG_1X1, mediaId,
  });
  runAct("media-opts");
  assert.equal($("slide-media-opts-dialog").open, true);
  $("slide-media-autoplay").checked = true;
  $("slide-media-loop").checked = true;
  $("slide-media-hide").checked = true;
  $("slide-media-vol").value = "55";
  $("slide-media-trim-st").value = "1.5";
  $("slide-media-trim-end").value = "9.5";
  h.userClick($("btn-slide-media-opts-ok"));
  assert.deepEqual(mediaEl.mediaOpts, {
    autoPlay: true, loop: true, volumePct: 55, hideDuringShow: true, trimStartMs: 1500, trimEndMs: 9500,
  });

  // 7. Animation sound option
  canvas.selectElement(sh.id);
  runAct("anim:entrance:fade");
  runAct("anim-pane");
  $("slide-anim-sound").value = "chime";
  $("slide-anim-sound").dispatchEvent({ type: "change", target: $("slide-anim-sound") });
  h.userClick($("btn-slide-anim-ok"));
  assert.equal(slide0.anims?.[0]?.sound, "chime");
  assert.equal(parity.playAnimSound("chime"), true);
  assert.equal(parity.playAnimSound(""), false);

  // 8. Outline view multi-level indentation (Tab/Shift+Tab)
  $("slide-title-zone").textContent = "슬라이드 제목";
  $("slide-lower-zone").textContent = "항목 1\n항목 2";
  slide0.title = "슬라이드 제목";
  slide0.lower = "항목 1\n항목 2";
  runAct("view-outline");
  const rows = [...$("slide-outline").children];
  assert.equal(rows.length, 3);
  rows[2].dispatchEvent({ type: "keydown", key: "Tab", target: rows[2], preventDefault() {}, stopPropagation() {} });
  assert.deepEqual(slide0.bulletLevels, [0, 1]);
  runAct("view-normal");

  // 9. Unmerged cell split (table-split-cell & splitUnmerged)
  const splitRes = tableSpan.splitUnmerged(
    [["A", "B", "C"], ["D", "E", "F"]],
    [],
    { row: 1, col: 1 },
  );
  assert.ok(splitRes);
  assert.equal(splitRes.rows[0].length, 4);
  assert.equal(splitRes.rows[1].length, 4);
  assert.deepEqual(splitRes.merges, [{ row: 0, col: 1, rowSpan: 1, colSpan: 2 }]);
  assert.equal(tableSpan.splitUnmerged([["A"]], [], { row: 0, col: 99 }), null);

  const tbl = canvas.addElement({ kind: "table", x: 50, y: 50, w: 300, h: 120, headerRow: false, rows: [["A", "B"], ["C", "D"]] });
  canvas.selectElement(tbl.id);
  const cell00 = Array.from(h.document.getElementById("slide-canvas-layer").querySelectorAll("td, th")).find((td) => td.dataset.rowIdx === "0" && td.dataset.colIdx === "0");
  cell00.dispatchEvent({ type: "click", target: cell00 });
  runAct("table-split-cell");
  assert.equal(tbl.rows[0].length, 3);
  assert.deepEqual(tbl.merges, [{ row: 1, col: 0, rowSpan: 1, colSpan: 2 }]);

  // 10. Slide size ensure-fit scaling
  const prevW = sh.w;
  runAct("slide-size");
  $("slide-size-kind").value = "4:3";
  $("slide-size-kind").dispatchEvent({ type: "change", target: $("slide-size-kind") });
  $("slide-size-fit-ensure").checked = true;
  $("slide-size-fit-maximize").checked = false;
  h.userClick($("btn-slide-size-ok"));
  assert.ok(sh.w < prevW, "ensure fit must scale down elements when width shrinks from 16:9 to 4:3");

  // 11. Serialize & hydrate roundtrip (including picture fillExt & masterElements)
  const imgId = h.host.__EASYOFFICE_SHEET_UTILS__.registerDocImage(PNG_1X1, "png");
  sh.fillExt = { kind: "picture", imageId: imgId, mime: "image/png" };
  const payload = codec.serializeDeckPayload([slide0], h.document, () => "");
  assert.equal(payload.fontScheme?.majorEa, "Noto Sans KR");
  assert.equal(payload.masterDefaults?.titleSizePt, 38);
  assert.equal(payload.masterElements?.length, 2);
  const wireSh = payload.slides[0].elements.find((e) => e.id === sh.id);
  assert.equal(wireSh.fillExt?.kind, "picture");
  assert.ok(typeof wireSh.fillExt.imageRef === "string");

  const rehydrated = codec.hydrateDecodedDeck(payload, h.host.__EASYOFFICE_RIBBON_CATALOG__.createEmptySlideStyleFields);
  assert.equal(rehydrated[0].fontScheme?.majorEa, "Noto Sans KR");
  assert.equal(rehydrated[0].masterElements?.length, 2);
  const reSh = rehydrated[0].elements.find((e) => e.id === sh.id);
  assert.equal(reSh.fillExt?.kind, "picture");
  assert.ok(reSh.fillExt.imageId);
});
