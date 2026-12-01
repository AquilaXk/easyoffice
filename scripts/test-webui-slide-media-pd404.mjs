import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";

// PD-404: 삽입 > 비디오 / 오디오 of the slide editor, the clip registry, the save and open payload, the players.

function mp4(len = 64) {
  const b = new Uint8Array(len).fill(5);
  b.set([0, 0, 0, 20, 0x66, 0x74, 0x79, 0x70, 0x69, 0x73, 0x6f, 0x6d]); // 20-byte `ftyp` box, brand "isom"
  return b;
}

const wav = () => new Uint8Array([0x52, 0x49, 0x46, 0x46, 36, 0, 0, 0, 0x57, 0x41, 0x56, 0x45, 0x66, 0x6d, 0x74, 0x20, 0, 0, 0, 0]);
const file = (name, bytes) => ({ name, arrayBuffer: async () => bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) });

async function openSlide() {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-media-pd404" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  const tool = h.host.__EASYOFFICE_CREATE_SLIDE_MEDIA__({ document: h.document, slideDeckState: [canvas.currentSlide()] }, canvas);
  return { h, canvas, tool, status: () => h.document.getElementById("status-command-feedback").textContent };
}

test("삽입 has 비디오 > 내 PC의 비디오 and 오디오 > 내 PC의 오디오, and each opens its own file picker", async () => {
  const { h } = await openSlide();
  const labels = (act) => h.document.querySelector(`#menu-bar [data-slide-act="${act}"] .md-label`)?.textContent;
  assert.equal(labels("insert-video"), "내 PC의 비디오");
  assert.equal(labels("insert-audio"), "내 PC의 오디오");
  const subs = [...h.document.querySelectorAll('[data-menu="insert-object"] .md-sub > .md-label')].map((n) => n.textContent);
  assert.ok(subs.includes("비디오") && subs.includes("오디오"));
  for (const [act, id, accept] of [["insert-video", "slide-video-file-input", ".mp4"], ["insert-audio", "slide-audio-file-input", ".mp3"]]) {
    const input = h.document.getElementById(id);
    assert.ok(input.getAttribute("accept").includes(accept));
    let clicked = 0;
    input.click = () => { clicked += 1; };
    assert.equal(h.host.__EASYOFFICE_SLIDE_RUN_ACT__(act), true);
    assert.equal(clicked, 1, act);
  }
});

test("a video file becomes a picture that plays it, and a selected one takes the pointer", async () => {
  const { h, canvas, tool, status } = await openSlide();
  await tool.insertFile("video", file("회의.mp4", mp4()));
  const el = canvas.getElements()[0];
  assert.equal(el.kind, "image");
  assert.equal(el.mediaKind, "video");
  assert.match(el.mediaId, /^m-\d+$/);
  assert.equal(el.alt, "회의");
  assert.match(status(), /비디오 삽입/);
  const player = h.document.getElementById("slide-canvas-layer").querySelector("video.slide-el-media");
  assert.ok(player, "the video plays inside the picture's frame");
  assert.equal(player.controls, true);
  assert.equal(h.document.getElementById("slide-canvas-layer").querySelector(".slide-el-image"), null, "the player replaces the poster in the frame");
  canvas.selectElement(el.id);
  const selected = h.document.getElementById("slide-canvas-layer").querySelector("video.slide-el-media");
  assert.equal(selected.classList.contains("is-passive"), false, "the first click selects, a selected clip takes the pointer");
});

test("an audio file keeps the speaker picture and gets a player bar", async () => {
  const { h, canvas, tool } = await openSlide();
  await tool.insertFile("audio", file("소리.WAV", wav()));
  const el = canvas.getElements()[0];
  assert.equal(el.mediaKind, "audio");
  const card = h.document.getElementById("slide-canvas-layer").querySelector(".slide-el--image");
  assert.equal(card.dataset.media, "audio");
  assert.ok(card.querySelector("img.slide-el-image") && card.querySelector("audio.slide-el-media"));
});

test("a wrong extension, a header that is not the format, an empty or huge file and a deck over the total are refused", async () => {
  const { h, canvas, tool, status } = await openSlide();
  const { MAX_CLIP_BYTES, MAX_TOTAL_BYTES } = h.host.__EASYOFFICE_SLIDE_MEDIA__;
  const text = new TextEncoder().encode("<html><script>alert(1)</script></html>");
  for (const [kind, name, bytes, pattern] of [
    ["video", "a.exe", mp4(), /mp4·m4v·mov 파일만/],
    ["video", "a.mp3", mp4(), /mp4·m4v·mov 파일만/],
    ["video", "a.mp4", text, /손상되었거나 mp4 파일이 아닙니다/],
    ["audio", "a.wav", mp4(), /손상되었거나 wav 파일이 아닙니다/],
    ["video", "a.mp4", new Uint8Array(0), /최대 8 MiB/],
    ["video", "a.mp4", mp4(MAX_CLIP_BYTES + 1), /최대 8 MiB/],
  ]) {
    await tool.insertFile(kind, file(name, bytes));
    assert.match(status(), pattern, name);
    assert.equal(canvas.getElements().length, 0, name);
  }
  await tool.insertFile("video", file("one.mp4", mp4(MAX_CLIP_BYTES - 1000)));
  assert.equal(canvas.getElements().length, 1);
  await tool.insertFile("video", file("two.mp4", mp4(MAX_TOTAL_BYTES - MAX_CLIP_BYTES + 2000)));
  assert.match(status(), /전체 미디어 용량 한도/);
  assert.equal(canvas.getElements().length, 1);
});

test("the save payload names a clip by mediaRef and carries its bytes once; the other payloads carry only the ref", async () => {
  const { h, canvas, tool } = await openSlide();
  await tool.insertFile("video", file("a.mp4", mp4(200)));
  const codec = h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  const deck = [canvas.currentSlide()];
  const save = codec.serializeDeckPayload(deck, h.document, () => "");
  const wire = save.slides[0].elements[0];
  assert.equal(wire.kind, "image");
  assert.equal(wire.mediaRef, "med-1");
  assert.equal(wire.mediaId, undefined);
  assert.equal(save.media.length, 1);
  assert.equal(save.media[0].ext, "mp4");
  assert.equal(Buffer.from(save.media[0].dataBase64, "base64").length, 200);
  const light = codec.serializeDeckPayload(deck, h.document);
  assert.equal(light.slides[0].elements[0].mediaRef, undefined, "lint and Copilot payloads carry the picture only: a mediaRef without its table is refused");
  assert.equal(light.slides[0].elements[0].mediaId, undefined);
  assert.equal(light.media, undefined, "and no bytes");
});

test("a deck opened from a file registers its media table and points the pictures at it; hostile entries are left out", async () => {
  const { h } = await openSlide();
  const codec = h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  const png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
  const b64 = (u8) => Buffer.from(u8).toString("base64");
  const res = {
    aspect: "16:9", orientation: "landscape", mediaDropped: 2,
    media: [
      { id: "med-1", ext: "mp4", dataBase64: b64(mp4()) },
      { id: "med-2", ext: "exe", dataBase64: b64(mp4()) },
      { id: "med-3", ext: "mp4", dataBase64: b64(new TextEncoder().encode("<svg onload=alert(1)>......")) },
    ],
    slides: [{ title: "", bullets: [], notes: "", layout: "blank", elements: [
      { kind: "image", id: "ok", x: 10, y: 10, w: 200, h: 100, mime: "image/png", dataBase64: png, mediaRef: "med-1" },
      { kind: "image", id: "bad-ext", x: 10, y: 10, w: 200, h: 100, mime: "image/png", dataBase64: png, mediaRef: "med-2" },
      { kind: "image", id: "bad-bytes", x: 10, y: 10, w: 200, h: 100, mime: "image/png", dataBase64: png, mediaRef: "med-3" },
      { kind: "image", id: "none", x: 10, y: 10, w: 200, h: 100, mime: "image/png", dataBase64: png },
    ] }],
  };
  const slides = codec.hydrateDecodedDeck(res, () => ({}));
  const byId = Object.fromEntries(slides[0].elements.map((e) => [e.id, e]));
  assert.equal(byId.ok.mediaKind, "video");
  assert.equal(byId["bad-ext"].mediaId, undefined);
  assert.equal(byId["bad-bytes"].mediaId, undefined);
  assert.equal(byId.none.mediaId, undefined);
  assert.match(h.document.getElementById("status-command-feedback").textContent, /미디어 2개는 넣지 않았습니다/);
});

test("in the show a click on a player plays it and does not move the show on; printing draws only the poster", async () => {
  const { h, canvas, tool } = await openSlide();
  await tool.insertFile("video", file("a.mp4", mp4()));
  const slide = canvas.currentSlide();
  const codec = h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  const layer = codec.renderStaticElementsLayer(h.document, slide, "16:9", {});
  const parent = h.document.createElement("div");
  parent.appendChild(layer);
  let advanced = 0;
  parent.addEventListener("click", () => { advanced += 1; });
  const player = layer.querySelector("video.slide-el-media");
  assert.ok(player);
  assert.equal(player.classList.contains("is-passive"), false);
  player.dispatchEvent({ type: "click" });
  assert.equal(advanced, 0);
  layer.querySelector(".slide-el").dispatchEvent({ type: "click" });
  assert.equal(advanced, 1, "a click elsewhere still moves on");
  const printed = codec.renderStaticElementsLayer(h.document, slide, "16:9", { forPrint: true });
  assert.equal(printed.querySelector("video, audio"), null);
  assert.ok(printed.querySelector(".slide-el-image"));
});

test("a save that would not fit one request is stopped with a message, and a deck opened frees the clips of the one before", async () => {
  const { h, canvas, tool, status } = await openSlide();
  const { MAX_CLIP_BYTES } = h.host.__EASYOFFICE_SLIDE_MEDIA__;
  await tool.insertFile("video", file("a.mp4", mp4(MAX_CLIP_BYTES)));
  const el = canvas.getElements()[0];
  const wire = () => ({ slides: [{ elements: [{ kind: "image", mediaId: el.mediaId }] }], images: [{ dataBase64: "A".repeat(6 * 1024 * 1024) }] });
  assert.throws(() => h.host.__EASYOFFICE_SLIDE_MEDIA__.wirePayload(wire(), true), /MiB\(Base64\)를 넘습니다/);
  assert.match(status(), /저장할 수 없습니다/);
  const small = { ...wire(), images: [{ dataBase64: "A".repeat(1024) }] };
  assert.equal(h.host.__EASYOFFICE_SLIDE_MEDIA__.wirePayload(small, true).media.length, 1, "a save that fits carries the clip");
  // The player asked for the clip's blob URL when it was drawn; opening another deck revokes it and forgets the clip.
  assert.ok(h.document.getElementById("slide-canvas-layer").querySelector("video.slide-el-media"));
  const before = h.revokedUrls.length;
  h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__.hydrateDecodedDeck({ aspect: "16:9", slides: [{ title: "", bullets: [], notes: "" }] }, () => ({}));
  assert.ok(h.revokedUrls.length > before, "the blob URL is revoked");
  assert.equal(h.host.__EASYOFFICE_SLIDE_MEDIA__.clipOf(el.mediaId), null);
});

test("pagehide revokes clip blob URLs and clears the registry unless persisted for bfcache", async () => {
  const { h, canvas, tool } = await openSlide();
  await tool.insertFile("video", file("a.mp4", mp4()));
  const el = canvas.getElements()[0];
  const src = h.document.getElementById("slide-canvas-layer").querySelector("video.slide-el-media").getAttribute("src");
  assert.match(src, /^blob:/);
  const before = h.revokedUrls.length;
  h.sandbox.dispatchWindowEvent("pagehide", { persisted: true });
  assert.equal(h.revokedUrls.length, before, "bfcache pagehide keeps blob URLs");
  assert.ok(h.host.__EASYOFFICE_SLIDE_MEDIA__.clipOf(el.mediaId), "bfcache pagehide keeps clip");
  h.sandbox.dispatchWindowEvent("pagehide", { persisted: false });
  assert.ok(h.revokedUrls.slice(before).includes(src), "non-persisted pagehide revokes the clip URL");
  assert.equal(h.host.__EASYOFFICE_SLIDE_MEDIA__.clipOf(el.mediaId), null, "clip registry is cleared");
});

test("closing the window frees clip blob URLs while cancelling close or leaving the pane keeps them", async () => {
  let closed = 0;
  let allowDiscard = false;
  const h = await createWorkspaceHarness({
    search: "?module=SLIDE&win=w-slide-media-close",
    close: () => { closed += 1; },
    hostEnvExtras: { confirm: () => allowDiscard },
  });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  const tool = h.host.__EASYOFFICE_CREATE_SLIDE_MEDIA__({ document: h.document, slideDeckState: [canvas.currentSlide()] }, canvas);
  await tool.insertFile("video", file("close.mp4", mp4()));
  const el = canvas.getElements()[0];
  const src = h.document.getElementById("slide-canvas-layer").querySelector("video.slide-el-media").getAttribute("src");
  assert.match(src, /^blob:/);
  const before = h.revokedUrls.length;

  // Leaving the SLIDE pane (closeAll) must keep clips alive.
  canvas.onLeaveModule();
  assert.equal(h.revokedUrls.length, before, "leaving the pane does not revoke blob URLs");
  assert.ok(h.host.__EASYOFFICE_SLIDE_MEDIA__.clipOf(el.mediaId), "leaving the pane keeps clip bytes");

  // Cancelling close on a dirty slide keeps clips alive.
  assert.equal(await h.host.__EASYOFFICE_CLOSE_REQUEST__(), false);
  assert.equal(closed, 0);
  assert.equal(h.revokedUrls.length, before, "cancelling close does not revoke blob URLs");
  assert.ok(h.host.__EASYOFFICE_SLIDE_MEDIA__.clipOf(el.mediaId));

  // Confirming close frees clips and revokes their blob URLs before closing the window.
  allowDiscard = true;
  assert.equal(await h.host.__EASYOFFICE_CLOSE_REQUEST__(), true);
  assert.equal(closed, 1);
  assert.ok(h.revokedUrls.slice(before).includes(src), "closing the window revokes the clip URL");
  assert.equal(h.host.__EASYOFFICE_SLIDE_MEDIA__.clipOf(el.mediaId), null, "closing the window clears the clip registry");
});

test("a failed element insert or a reset mid-insert leaks neither clips nor blob URLs", async () => {
  const { h, canvas } = await openSlide();
  let lastRegisteredId = null;
  const media = h.host.__EASYOFFICE_SLIDE_MEDIA__;
  const fakeCanvas = {
    stageSize: () => canvas.stageSize(),
    addElement: (spec) => { lastRegisteredId = spec.mediaId; return null; },
  };
  const failingTool = h.host.__EASYOFFICE_CREATE_SLIDE_MEDIA__({ document: h.document, slideDeckState: [canvas.currentSlide()] }, fakeCanvas);
  // Make videoFrame actually call urlOf so a blob URL is created even when addElement refuses.
  const origCreate = h.document.createElement.bind(h.document);
  h.document.createElement = (tag) => {
    const node = origCreate(tag);
    if (tag === "canvas") node.getContext = () => ({ fillRect() {}, rect() {}, beginPath() {}, moveTo() {}, lineTo() {}, closePath() {}, fill() {}, drawImage() {} });
    if (tag === "video") {
      const origSetAttr = node.setAttribute.bind(node);
      node.setAttribute = (k, v) => {
        origSetAttr(k, v);
        if (k === "src" && v) queueMicrotask(() => node.dispatchEvent({ type: "error" }));
      };
    }
    return node;
  };
  const before = h.revokedUrls.length;
  await failingTool.insertFile("video", file("cap.mp4", mp4()));
  assert.ok(lastRegisteredId, "clip was registered before addElement rejected it");
  assert.equal(media.clipOf(lastRegisteredId), null, "rejected insert removes the orphan clip");
  assert.ok(h.revokedUrls.length > before, "rejected insert revokes the orphan blob URL");

  // Concurrent reset while videoFrame is pending must abort immediately without waiting 4s or inserting a dangling clip.
  let addedAfterReset = 0;
  let videoLoadCalls = 0;
  let fireLateError = null;
  h.document.createElement = (tag) => {
    const node = origCreate(tag);
    if (tag === "canvas") node.getContext = () => ({ drawImage() {} });
    if (tag === "video") {
      node.load = () => { videoLoadCalls += 1; };
      const origSetAttr = node.setAttribute.bind(node);
      node.setAttribute = (k, v) => {
        origSetAttr(k, v);
        if (k === "src" && v) fireLateError = () => node.dispatchEvent({ type: "error" });
      };
    }
    return node;
  };
  const raceCanvas = { stageSize: () => canvas.stageSize(), addElement: () => { addedAfterReset += 1; return {}; } };
  const raceTool = h.host.__EASYOFFICE_CREATE_SLIDE_MEDIA__({ document: h.document, slideDeckState: [canvas.currentSlide()] }, raceCanvas);
  const startedAt = Date.now();
  const pending = raceTool.insertFile("video", file("race.mp4", mp4()));
  await flushAsyncTurns(4);
  media.reset();
  await pending;
  assert.ok(Date.now() - startedAt < 1000, "reset cancels pending videoFrame decode immediately instead of waiting 4s");
  assert.ok(videoLoadCalls >= 1, "cancelled video element releases decoder resources via load()");
  fireLateError?.();
  assert.equal(addedAfterReset, 0, "a deck reset while decoding the poster aborts without inserting a dangling clip");
});

test("reset while reading file bytes aborts without registering clips or creating blob URLs", async () => {
  const { h, canvas, tool } = await openSlide();
  const media = h.host.__EASYOFFICE_SLIDE_MEDIA__;
  let resolveBuf = null;
  const slowFile = { name: "slow.mp4", arrayBuffer: () => new Promise((resolve) => { resolveBuf = resolve; }) };
  const origCreateUrl = h.host.URL.createObjectURL;
  let createdUrls = 0;
  h.host.URL.createObjectURL = (blob) => { createdUrls += 1; return origCreateUrl(blob); };
  const pending = tool.insertFile("video", slowFile);
  await flushAsyncTurns(3);
  media.reset();
  const buf = mp4();
  resolveBuf(buf.buffer.slice(buf.byteOffset, buf.byteOffset + buf.byteLength));
  await pending;
  assert.equal(canvas.getElements().length, 0, "no element inserted after reset");
  assert.equal(createdUrls, 0, "no blob URL allocated after reset");
});

test("concurrent inserts cannot exceed MAX_TOTAL_BYTES and rejected clip revokes its blob URL", async () => {
  const { h, canvas, tool, status } = await openSlide();
  const media = h.host.__EASYOFFICE_SLIDE_MEDIA__;
  const origCreate = h.document.createElement.bind(h.document);
  let finishVideoDecode = null;
  h.document.createElement = (tag) => {
    const node = origCreate(tag);
    if (tag === "canvas") node.getContext = () => ({ fillRect() {}, rect() {}, beginPath() {}, moveTo() {}, lineTo() {}, closePath() {}, fill() {}, drawImage() {} });
    if (tag === "video") {
      const origSetAttr = node.setAttribute.bind(node);
      node.setAttribute = (k, v) => {
        origSetAttr(k, v);
        if (k === "src" && v) finishVideoDecode = () => node.dispatchEvent({ type: "error" });
      };
    }
    return node;
  };
  const sixMibWav = () => {
    const b = new Uint8Array(6 * 1024 * 1024);
    b.set(wav());
    return b;
  };
  const before = h.revokedUrls.length;
  const firstPending = tool.insertFile("video", file("first.mp4", mp4(6 * 1024 * 1024)));
  await flushAsyncTurns(4);
  assert.equal(typeof finishVideoDecode, "function", "first video paused in poster decode");
  await tool.insertFile("audio", file("second.wav", sixMibWav()));
  assert.equal(canvas.getElements().length, 1, "second audio inserted while first video is decoding");
  finishVideoDecode();
  await firstPending;
  assert.equal(canvas.getElements().length, 1, "concurrent first video is rejected when total would exceed 10 MiB");
  assert.ok(media.deckBytes([canvas.currentSlide()]) <= media.MAX_TOTAL_BYTES, "deck bytes stay within MAX_TOTAL_BYTES");
  assert.match(status(), /전체 미디어 용량 한도/);
  assert.ok(h.revokedUrls.length > before, "rejected concurrent video revokes its blob URL");
});

test("hydrate enforces total byte cap, deduplicates media ids, and drops unreferenced orphan clips", async () => {
  const { h } = await openSlide();
  const codec = h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  const media = h.host.__EASYOFFICE_SLIDE_MEDIA__;
  const png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
  const b64 = (u8) => Buffer.from(u8).toString("base64");
  const sixMib = mp4(6 * 1024 * 1024);
  const res = {
    aspect: "16:9", orientation: "landscape",
    media: [
      { id: "med-dup", ext: "mp4", dataBase64: b64(mp4(64)) },
      { id: "med-dup", ext: "mp4", dataBase64: b64(mp4(128)) },
      { id: "med-orphan", ext: "mp4", dataBase64: b64(mp4(96)) },
      { id: "med-big-1", ext: "mp4", dataBase64: b64(sixMib) },
      { id: "med-big-2", ext: "mp4", dataBase64: b64(sixMib) },
    ],
    slides: [{ title: "", bullets: [], notes: "", layout: "blank", elements: [
      { kind: "image", id: "e-dup", x: 10, y: 10, w: 100, h: 100, mime: "image/png", dataBase64: png, mediaRef: "med-dup" },
      { kind: "image", id: "e-big-1", x: 10, y: 10, w: 100, h: 100, mime: "image/png", dataBase64: png, mediaRef: "med-big-1" },
      { kind: "image", id: "e-big-2", x: 10, y: 10, w: 100, h: 100, mime: "image/png", dataBase64: png, mediaRef: "med-big-2" },
    ] }],
  };
  const slides = codec.hydrateDecodedDeck(res, () => ({}));
  const byId = Object.fromEntries(slides[0].elements.map((e) => [e.id, e]));
  assert.equal(media.clipOf(byId["e-dup"].mediaId).bytes.length, 64, "duplicate media id keeps first entry without leaking second");
  assert.ok(byId["e-big-1"].mediaId, "first 6 MiB clip fits the 10 MiB budget");
  assert.equal(byId["e-big-2"].mediaId, undefined, "second 6 MiB clip exceeding 10 MiB total budget is refused");
  // Verify no orphan clips remain registered beyond the two attached clips.
  const kept = new Set([byId["e-dup"].mediaId, byId["e-big-1"].mediaId]);
  for (let n = 1; n <= 16; n += 1) {
    const id = "m-" + n;
    if (!kept.has(id)) assert.equal(media.clipOf(id), null, `orphan clip ${id} was released`);
  }
});
