import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem, switchModule } from "./test-support/modules.mjs";

// PD-443: 글꼴 크기 크게·작게, 취소선, 문자 간격, 전환 ▸ 타이밍 (소리·기간) and 전환·애니메이션 미리 보기 of the slide editor.

async function openSlide() {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-pd443" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);
  return h;
}

const $ = (document, id) => document.getElementById(id);
const run = (h, name) => h.host.__EASYOFFICE_SLIDE_RUN_ACT__(name);
const status = (h) => $(h.document, "status-command-feedback").textContent;
const act = (document, name) => {
  const item = document.querySelector(`#menu-bar [data-slide-act="${name}"]`);
  assert.ok(item, `missing menu item ${name}`);
  return item;
};
const undo = async (h) => {
  h.userClick(studioItem(h.document, "studio-undo"));
  await flushAsyncTurns(6);
};
const add = (canvas, over = {}) => canvas.addElement({ kind: "textbox", x: 40, y: 40, w: 300, h: 60, text: "가나다라", fontSizePt: 18, ...over });
const wavBytes = (len = 64) => {
  const b = new Uint8Array(len).fill(1);
  b.set([0x52, 0x49, 0x46, 0x46, 36, 0, 0, 0, 0x57, 0x41, 0x56, 0x45]);
  return b;
};
const file = (name, bytes) => ({ name, arrayBuffer: async () => bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) });

test("the size ladder steps to the next standard size, stays at its ends and rounds a size between two steps", async () => {
  const h = await openSlide();
  const { SIZE_STEPS, stepSize } = h.host.__EASYOFFICE_SLIDE_FONT_STEPS__;
  assert.deepEqual([...SIZE_STEPS], [8, 9, 10, 10.5, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 40, 44, 48, 54, 60, 66, 72, 80, 88, 96]);
  assert.equal(stepSize(18, 1), 20);
  assert.equal(stepSize(18, -1), 16);
  assert.equal(stepSize(10, 1), 10.5);
  assert.equal(stepSize(10.5, -1), 10);
  assert.equal(stepSize(13, 1), 14);
  assert.equal(stepSize(13, -1), 12);
  assert.equal(stepSize(96, 1), 96);
  assert.equal(stepSize(8, -1), 8);
  assert.equal(stepSize(Number.NaN, 1), 8);
  assert.equal(stepSize(1e9, -1), 96);
});

test("서식 has 글꼴 크기 크게·작게 with their keys, and the keys are bound in the slide window only", async () => {
  const h = await openSlide();
  assert.equal(act(h.document, "font-grow").querySelector(".md-label").textContent, "글꼴 크기 크게");
  assert.equal(act(h.document, "font-shrink").querySelector(".md-label").textContent, "글꼴 크기 작게");
  const bindings = h.host.__EASYOFFICE_RIBBON_CATALOG__.WORKSPACE_SHORTCUT_BINDINGS;
  assert.deepEqual(bindings.filter((b) => b.keys === "Ctrl+Shift+>").map((b) => [b.module, b.action]), [["SLIDE", "slide-font-grow"]]);
  assert.deepEqual(bindings.filter((b) => b.keys === "Ctrl+Shift+<").map((b) => [b.module, b.action]), [["SLIDE", "slide-font-shrink"]]);
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  canvas.selectElement(canvas.getElements()[0].id);
  assert.equal(h.sandbox.dispatchWindowKeydown({ key: ">", ctrlKey: true, shiftKey: true }).defaultPrevented, true);
  assert.equal(canvas.getElements()[0].fontSizePt, 20);
  assert.equal(h.sandbox.dispatchWindowKeydown({ key: "<", ctrlKey: true, shiftKey: true }).defaultPrevented, true);
  h.sandbox.dispatchWindowKeydown({ key: "<", ctrlKey: true, shiftKey: true });
  assert.equal(canvas.getElements()[0].fontSizePt, 16);
});

test("글꼴 크기 크게 and 작게 change a whole object, several objects each from their own size, as one undo step", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas, { fontSizePt: 18 });
  add(canvas, { y: 140, fontSizePt: 11 });
  const [a, b] = canvas.getElements().map((e) => e.id);
  canvas.selectElement(a);
  assert.equal(run(h, "font-grow"), true);
  assert.equal(canvas.getElements()[0].fontSizePt, 20);
  assert.equal(canvas.getElements()[1].fontSizePt, 11, "the other object stays");
  canvas.setSelectedIds([a, b]);
  run(h, "font-grow");
  assert.deepEqual(canvas.getElements().map((e) => e.fontSizePt), [24, 12]);
  await undo(h);
  assert.deepEqual(canvas.getElements().map((e) => e.fontSizePt), [20, 11], "one undo takes back the change of both objects");
  canvas.setSelectedIds([a, b]);
  run(h, "font-shrink");
  assert.deepEqual(canvas.getElements().map((e) => e.fontSizePt), [18, 10.5]);
});

test("글꼴 크기 크게 at the largest size says so and records no undo step; nothing selected says what to select", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas, { fontSizePt: 96 });
  canvas.selectElement(canvas.getElements()[0].id);
  run(h, "font-grow");
  assert.equal(canvas.getElements()[0].fontSizePt, 96);
  assert.match(status(h), /더 키울 수 없습니다/);
  canvas.clearSelection();
  run(h, "font-grow");
  assert.match(status(h), /텍스트 상자나 도형을 먼저 선택하세요/);
});

test("글꼴 크기 크게 on the selected text changes only that text and keeps the rest", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas, { text: "앞뒤끝", fontSizePt: 18 });
  const el = canvas.getElements()[0];
  canvas.selectElement(el.id);
  el._eoRunSelection = [1, 2];
  run(h, "font-grow");
  const runs = canvas.getElements()[0].paragraphs[0].runs;
  assert.deepEqual(runs.map((r) => [r.text, r.fontSizePt]), [["앞", undefined], ["뒤", 20], ["끝", undefined]]);
  assert.equal(canvas.getElements()[0].fontSizePt, 18, "the object's own size stays");
});

test("취소선 turns on, then off when everything selected has it, and a run keeps its own", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  add(canvas, { y: 140, strike: true });
  const [a, b] = canvas.getElements().map((e) => e.id);
  canvas.setSelectedIds([a, b]);
  run(h, "font-strike");
  assert.deepEqual(canvas.getElements().map((e) => Boolean(e.strike)), [true, true], "one of them lacks it, so it goes on for both");
  assert.match(status(h), /취소선: 켬/);
  run(h, "font-strike");
  assert.deepEqual(canvas.getElements().map((e) => Boolean(e.strike)), [false, false]);
  await undo(h);
  assert.deepEqual(canvas.getElements().map((e) => Boolean(e.strike)), [true, true], "one undo step");
  canvas.selectElement(a);
  canvas.getElements()[0]._eoRunSelection = [0, 2];
  run(h, "font-strike");
  const runs = canvas.getElements()[0].paragraphs[0].runs;
  assert.deepEqual(runs.map((r) => r.strike ?? canvas.getElements()[0].strike), [false, true], "the selected text of a struck object turns it off and the rest keeps it");
  const card = h.document.querySelector(`#slide-canvas-layer [data-element-id="${b}"] .slide-el-textbox`);
  assert.match(card.style.textDecoration, /line-through/);
});

test("문자 간격 sets a preset, 표준 clears it, and a run of an object with its own spacing keeps what it has", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  canvas.selectElement(canvas.getElements()[0].id);
  const expected = { "very-tight": -300, tight: -150, loose: 300, "very-loose": 600 };
  for (const [name, spc] of Object.entries(expected)) {
    assert.equal(run(h, `char-spacing:${name}`), true);
    assert.equal(canvas.getElements()[0].spc, spc, name);
  }
  const card = () => h.document.querySelector(`#slide-canvas-layer [data-element-id="${canvas.getElements()[0].id}"] .slide-el-textbox`);
  assert.equal(card().style.letterSpacing, "0.33em", "6 pt on 18 pt text");
  run(h, "char-spacing:normal");
  assert.equal(canvas.getElements()[0].spc, undefined);
  assert.equal(run(h, "char-spacing:huge"), false, "an unknown preset is no command");
  canvas.getElements()[0]._eoRunSelection = [0, 2];
  run(h, "char-spacing:loose");
  assert.deepEqual(canvas.getElements()[0].paragraphs[0].runs.map((r) => r.spc), [300, undefined]);
});

test("기타 간격… takes 간격 and 값, refuses a value out of range and applies to the selection as one undo step", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas, { spc: 300 });
  canvas.selectElement(canvas.getElements()[0].id);
  h.userClick(act(h.document, "char-spacing-dialog"));
  const dialog = $(h.document, "slide-spacing-dialog");
  assert.equal(dialog.open, true);
  assert.equal($(h.document, "slide-spacing-kind").value, "expanded");
  assert.equal($(h.document, "slide-spacing-value").value, "3", "the spacing the object has");
  $(h.document, "slide-spacing-value").value = "5000";
  h.userClick($(h.document, "btn-slide-spacing-ok"));
  assert.equal(dialog.open, true, "a value past 1584 pt keeps the dialog open");
  assert.match($(h.document, "slide-spacing-status").textContent, /범위/);
  assert.equal(canvas.getElements()[0].spc, 300);
  $(h.document, "slide-spacing-kind").value = "condensed";
  $(h.document, "slide-spacing-value").value = "1.5";
  h.userClick($(h.document, "btn-slide-spacing-ok"));
  assert.equal(dialog.open, false);
  assert.equal(canvas.getElements()[0].spc, -150);
  await undo(h);
  assert.equal(canvas.getElements()[0].spc, 300);
});

test("strike and spacing travel in the save payload, and hostile values are dropped", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas, { strike: true, spc: -150 });
  const codec = h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  const wire = codec.serializeDeckPayload([canvas.currentSlide()], h.document, null).slides[0].elements[0];
  assert.equal(wire.strike, true);
  assert.equal(wire.spc, -150);
  const fx = h.host.__EASYOFFICE_SLIDE_FX__;
  for (const spc of [400001, -400001, 1.5, "3", Number.NaN, Infinity, null]) assert.equal(fx.normalize({ spc }, "textbox").spc, undefined, String(spc));
  assert.equal(fx.normalize({ spc: 400000 }, "textbox").spc, 400000);
  assert.equal(fx.normalize({ strike: "yes" }, "textbox").strike, undefined);
  assert.equal(fx.normalize({ strike: true, spc: 5 }, "image").strike, undefined, "a picture has no text");
  const parity = h.host.__EASYOFFICE_SLIDE_PARITY__;
  const runs = parity.normalizeParagraphs([{ runs: [{ text: "a", strike: false, spc: 0 }, { text: "b", strike: "x", spc: 1e9 }] }])[0].runs;
  assert.deepEqual(runs, [{ text: "a", strike: false, spc: 0 }, { text: "b" }]);
});

test("화면 전환 takes 기간 in seconds (blank is the show's own) and refuses one past 60 seconds", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  h.userClick(act(h.document, "transition-dialog"));
  assert.equal($(h.document, "slide-trans-duration").value, "");
  $(h.document, "slide-trans-duration").value = "2.5";
  h.userClick($(h.document, "btn-slide-trans-ok"));
  assert.equal(canvas.currentSlide().transitionMs, 2500);
  h.userClick(act(h.document, "transition-dialog"));
  assert.equal($(h.document, "slide-trans-duration").value, "2.5");
  for (const bad of ["61", "-1", "abc"]) {
    $(h.document, "slide-trans-duration").value = bad;
    h.userClick($(h.document, "btn-slide-trans-ok"));
    assert.equal($(h.document, "slide-trans-dialog").open, true, `${bad} keeps the dialog open`);
    assert.match($(h.document, "slide-trans-status").textContent, /0~60초/);
    assert.equal(canvas.currentSlide().transitionMs, 2500);
  }
  $(h.document, "slide-trans-duration").value = "";
  h.userClick($(h.document, "btn-slide-trans-ok"));
  assert.equal(canvas.currentSlide().transitionMs, undefined);
  const ext = h.host.__EASYOFFICE_SLIDE_EXT__;
  assert.equal(ext.normalize({ transitionMs: 60001 }, new Set()).transitionMs, undefined);
  assert.equal(ext.normalize({ transitionMs: 1.5 }, new Set()).transitionMs, undefined);
  assert.equal(ext.normalize({ transitionMs: 60000 }, new Set()).transitionMs, 60000);
});

test("소리 lists 없음 and [다른 소리…]; a chosen audio file becomes the slide's sound, 모두 적용 gives every slide a copy", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  h.userClick($(h.document, "btn-add-slide"));
  h.userClick(act(h.document, "transition-dialog"));
  const list = $(h.document, "slide-trans-sound");
  assert.deepEqual([...list.querySelectorAll("option")].map((o) => o.textContent), ["없음", "[다른 소리…]"]);
  let picked = 0;
  $(h.document, "slide-trans-sound-file").click = () => { picked += 1; };
  list.value = "other";
  list.dispatchEvent({ type: "change", target: list });
  assert.equal(picked, 1, "[다른 소리…] opens the file picker");
  assert.equal(list.value, "none", "and leaves the list where it was until a file comes");
  const input = $(h.document, "slide-trans-sound-file");
  input.files = [file("딩동.wav", wavBytes())];
  input.dispatchEvent({ type: "change", target: input });
  await flushAsyncTurns(6);
  assert.deepEqual([...list.querySelectorAll("option")].map((o) => o.textContent), ["없음", "딩동", "[다른 소리…]"]);
  assert.equal(list.value, "current");
  h.userClick($(h.document, "btn-slide-trans-all"));
  const slides = [canvas.currentSlide()];
  const deck = h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  const payload = deck.serializeDeckPayload(slides, h.document, (n) => n.textContent);
  assert.equal(payload.slides[0].transitionSound.name, "딩동");
  assert.equal(payload.slides[0].transitionSound.mediaRef, "med-1");
  assert.equal(payload.slides[0].transitionSound.mediaId, undefined);
  assert.equal(payload.media.length, 1);
  assert.equal(payload.media[0].ext, "wav");
  const without = deck.serializeDeckPayload(slides, h.document, null);
  assert.equal(without.slides[0].transitionSound, undefined, "a payload without the media table names no sound");
  h.userClick(act(h.document, "transition-dialog"));
  assert.equal($(h.document, "slide-trans-sound").value, "current", "the dialog shows the sound the slide has");
  $(h.document, "slide-trans-sound").value = "none";
  $(h.document, "slide-trans-sound").dispatchEvent({ type: "change", target: $(h.document, "slide-trans-sound") });
  h.userClick($(h.document, "btn-slide-trans-ok"));
  assert.equal(canvas.currentSlide().transitionSound, undefined);
});

test("a transition sound that is not an audio file, has a wrong header or is too big is refused with a reason", async () => {
  const h = await openSlide();
  const media = h.host.__EASYOFFICE_SLIDE_MEDIA__;
  const text = new TextEncoder().encode("<html><script>alert(1)</script></html>");
  const mp4 = new Uint8Array(64).fill(5);
  mp4.set([0, 0, 0, 20, 0x66, 0x74, 0x79, 0x70, 0x69, 0x73, 0x6f, 0x6d]);
  for (const [name, bytes, pattern] of [
    ["a.exe", wavBytes(), /mp3·m4a·wav 파일만/],
    ["a.mp4", mp4, /mp3·m4a·wav 파일만/],
    ["a.wav", text, /손상되었거나 wav 파일이 아닙니다/],
    ["a.wav", new Uint8Array(0), /최대 8 MiB/],
    ["a.wav", wavBytes(media.MAX_CLIP_BYTES + 1), /최대 8 MiB/],
  ]) {
    const got = await media.registerAudioFile(file(name, bytes), []);
    assert.match(got.error, pattern, name);
    assert.equal(got.id, undefined);
  }
  const ok = await media.registerAudioFile(file('<b>소"리&.mp3', Uint8Array.from([0xff, 0xfb, 0x90, 0, 0, 0, 0, 0, 0, 0, 0, 0])), []);
  assert.equal(ok.name, "b소리", "markup characters are cut from the name");
  // The deck total counts the sounds of the slides.
  const big = await media.registerAudioFile(file("b.wav", wavBytes(media.MAX_CLIP_BYTES)), []);
  const over = await media.registerAudioFile(file("c.wav", wavBytes(media.MAX_CLIP_BYTES)), [{ transitionSound: { mediaId: big.id } }]);
  assert.match(over.error, /전체 미디어 용량 한도/);
});

test("a sound of an opened file is attached to its slide, and a clip that is no audio is not", async () => {
  const h = await openSlide();
  const codec = h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  const b64 = (bytes) => Buffer.from(bytes).toString("base64");
  const res = {
    media: [{ id: "med-1", ext: "wav", dataBase64: b64(wavBytes()) }, { id: "med-2", ext: "mp3", dataBase64: b64(Uint8Array.from([0xff, 0xfb, 0x90, 0, 0, 0, 0, 0, 0, 0, 0, 0])) }],
    slides: [
      { title: "a", transitionMs: 1500, transitionSound: { name: "딩", mediaRef: "med-1" } },
      { title: "b", transitionSound: { name: "없는 표", mediaRef: "med-9" } },
    ],
  };
  const slides = codec.hydrateDecodedDeck(res, () => ({}));
  assert.equal(slides[0].transitionMs, 1500);
  assert.equal(slides[0].transitionSound.name, "딩");
  assert.equal(h.host.__EASYOFFICE_SLIDE_MEDIA__.clipOf(slides[0].transitionSound.mediaId).kind, "audio");
  assert.equal(slides[1].transitionSound, undefined);
});

test("전환 미리 보기 draws the slide over the stage once with its effect, side and run time, then goes", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  h.userClick($(h.document, "btn-add-slide"));
  const slide = canvas.currentSlide();
  Object.assign(slide, { transition: "wipe", transitionDir: "top", transitionMs: 2000 });
  h.userClick(act(h.document, "transition-preview"));
  const layer = $(h.document, "slide-stage-box").querySelector(".slide-preview-layer");
  assert.ok(layer, "the preview is on the stage");
  const frames = layer.querySelectorAll(".slide-show-frame");
  assert.equal(frames.length, 2, "the slide before it stays under the slide that comes in");
  const frame = frames[frames.length - 1];
  assert.equal(frame.dataset.transition, "wipe");
  assert.equal(frame.dataset.dir, "u");
  assert.equal(frame.style.getPropertyValue("--slide-trans-dur"), "2000ms");
  layer.dispatchEvent({ type: "click", target: layer });
  assert.equal($(h.document, "slide-stage-box").querySelector(".slide-preview-layer"), null, "a click ends it");
});

test("a click that ends 전환 미리 보기 also stops its sound and lets go of the source", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  const media = h.host.__EASYOFFICE_SLIDE_MEDIA__;
  const got = await media.registerAudioFile(file("종.wav", wavBytes()), []);
  canvas.currentSlide().transitionSound = { name: "종", mediaId: got.id };
  const players = [];
  h.host.Audio = class {
    constructor(src) { this.attrs = { src }; this.paused = false; this.loaded = 0; players.push(this); }
    play() { return Promise.resolve(); }
    pause() { this.paused = true; }
    removeAttribute(name) { delete this.attrs[name]; }
    load() { this.loaded += 1; }
  };
  h.host.URL = h.host.URL ?? {};
  h.host.URL.createObjectURL = h.host.URL.createObjectURL ?? (() => "blob:eo-test");
  h.userClick(act(h.document, "transition-preview"));
  assert.equal(players.length, 1, "the preview plays the slide's sound");
  const layer = $(h.document, "slide-stage-box").querySelector(".slide-preview-layer");
  layer.dispatchEvent({ type: "click", target: layer });
  assert.equal(players[0].paused, true, "a click on the preview stops the sound");
  assert.equal(players[0].attrs.src, undefined, "and lets go of its source");
  assert.equal(players[0].loaded, 1);
});

test("애니메이션 미리 보기 plays the click steps one after the other with no click, and a slide without any says so", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  const stage = () => $(h.document, "slide-stage-box");
  const stopPreview = () => {
    const layer = stage().querySelector(".slide-preview-layer");
    if (layer) layer.dispatchEvent({ type: "click", target: layer });
  };
  h.userClick(act(h.document, "anim-preview"));
  assert.match(status(h), /애니메이션이 없습니다/);
  stopPreview();
  assert.equal(stage().querySelector(".slide-preview-layer"), null);
  add(canvas);
  const id = canvas.getElements()[0].id;
  canvas.currentSlide().anims = [
    { target: id, class: "entrance", effect: "fade", start: "onClick", durationMs: 500, delayMs: 0, direction: "bottom" },
    { target: id, class: "emphasis", effect: "spin", start: "onClick", durationMs: 500, delayMs: 0, direction: "bottom" },
  ];
  h.userClick(act(h.document, "anim-preview"));
  const layer = stage().querySelector(".slide-preview-layer");
  assert.ok(layer, "the animations play on a copy of the slide over the stage");
  assert.equal(layer.getAttribute("aria-label"), "애니메이션 미리 보기");
  assert.ok(layer.querySelector(`[data-element-id="${id}"]`), "the object is on the copy");
  assert.equal(layer.querySelector(".slide-show-frame").dataset.transition, "none", "an animation preview has no slide transition");
  stopPreview();
  assert.equal(stage().querySelector(".slide-preview-layer"), null, "a click ends it and takes its timers with it");
  assert.equal(canvas.currentSlide().anims.length, 2, "nothing is written to the slide");
});
