import test from "node:test";
import assert from "node:assert/strict";
import { allElements, makeTestPng, openPasteEditor, shape } from "./test-support/paste-harness.mjs";
import { flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem } from "./test-support/modules.mjs";

// 붙여넣기 옵션 (원본 서식 유지, 서식 병합, 그림, 텍스트만 유지) and 선택하여 붙여넣기 of the word processor window (PD-446). The
// clipboard is untrusted: every format goes through the clean-up and the inert parser of `doc-paste.js`, and what the page
// receives is text, the values the editor checks and pictures that passed the picture check.

const PNG_1x1 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg==";
const ALLOWED_TAGS = new Set(["P", "H1", "H2", "H3", "H4", "H5", "H6", "SPAN", "A", "BR", "UL", "OL", "LI", "TABLE", "TBODY", "TR", "TD", "IMG", "SECTION", "FOOTER"]);
const ALLOWED_ATTRIBUTES = new Set(["class", "style", "href", "src", "alt", "title", "contenteditable", "colspan", "rowspan", "data-eo-hf"]);

// A clipboard of the system (`navigator.clipboard`): `entries` maps a type to text, or to bytes for a picture.
function systemClipboard(entries, extra = {}) {
  const sys = {
    items: [],
    async read() {
      return this.items;
    },
    async readText() {
      return this.text ?? "";
    },
    text: "",
    ...extra,
  };
  sys.set = (next) => {
    sys.items = Object.keys(next).length === 0 ? [] : [clipItem(next)];
    sys.text = typeof next["text/plain"] === "string" ? next["text/plain"] : "";
  };
  sys.set(entries);
  return sys;
}

const clipItem = (entries) => ({
  types: Object.keys(entries),
  async getType(type) {
    const val = entries[type];
    if (val instanceof Uint8Array) return { size: val.byteLength, type, arrayBuffer: async () => val.buffer.slice(val.byteOffset, val.byteOffset + val.byteLength) };
    if (val && typeof val === "object") return val;
    return { size: Buffer.byteLength(val, "utf8"), type, text: async () => val };
  },
});

async function openWith(entries, paragraphs = ["앞뒤"]) {
  const sys = systemClipboard(entries);
  const t = await openPasteEditor({ paragraphs, clipboard: sys });
  const para = t.blocks()[0];
  t.select(para.firstChild, 1, para.firstChild, 1);
  const run = async (cmd) => {
    t.userClick(studioItem(t.document, cmd));
    await flushAsyncTurns(24);
  };
  return { ...t, sys, run };
}

function assertCleanTree(editor) {
  for (const el of allElements(editor)) {
    assert.ok(ALLOWED_TAGS.has(el.tagName), "tag " + el.tagName);
    for (const name of el._attrs.keys()) {
      assert.ok(ALLOWED_ATTRIBUTES.has(name) || name.startsWith("data-eo-"), `attribute ${name} on ${el.tagName}`);
      assert.ok(!name.startsWith("on"), "event attribute " + name);
    }
    const href = el.getAttribute("href");
    if (href !== null) assert.match(href, /^(?:https?:\/\/|mailto:)/i);
    const src = el.getAttribute("src");
    if (src !== null) assert.ok(!/^(?:https?|file|ftp|javascript):/i.test(src), "src " + src);
    assert.ok(!/url\(|expression|javascript|@import/i.test(el.getAttribute("style") ?? ""), "style");
  }
}

// The caret inside the last text node of the editor (a paste may leave pictures and spans before it).
function caretInLastText(t) {
  const texts = [];
  const walk = (node) => node.childNodes.forEach((c) => (c.nodeType === 3 ? texts.push(c) : walk(c)));
  walk(t.editor);
  const last = texts.at(-1);
  t.select(last, 0, last, 0);
}

const RICH ='<p style="text-align:center;font-family:Arial;font-size:20pt;color:#ff0000"><b>굵게</b> <i>기울임</i> <span style="color:#00ff00;font-size:30pt">초록</span> <a href="https://example.com/a">링크</a></p>';

test("the menu names the four paste options in the order of the paste menu, and 선택하여 붙여넣기", async () => {
  const t = await openWith({});
  const labels = ["paste-keep-source", "paste-merge", "paste-picture", "paste-text-only"].map((cmd) => studioItem(t.document, cmd)?.querySelector(".md-label")?.textContent);
  assert.deepEqual(labels, ["원본 서식 유지", "서식 병합", "그림", "텍스트만 유지"]);
  assert.equal(studioItem(t.document, "paste-keep-source").closest(".md-sub").querySelector(":scope > .md-label").textContent, "붙여넣기 옵션");
  assert.equal(studioItem(t.document, "paste-special")?.querySelector(".md-label")?.textContent, "선택하여 붙여넣기…");
});

test("원본 서식 유지 keeps the look of the source: size, color, alignment, bold, italic and the link", async () => {
  const t = await openWith({ "text/html": RICH, "text/plain": "굵게 기울임 초록 링크" });
  await t.run("paste-keep-source");
  const out = t.editor.textContent;
  assert.equal(out, "앞굵게 기울임 초록 링크뒤");
  const html = t.blocks().map(shape).join("");
  assert.match(html, /b\b/);
  assert.match(html, /c00FF00|c00ff00/i, "the green is kept");
  assert.match(html, /@https:\/\/example\.com\/a/);
  assert.equal(t.steps(), 1, "one undo step");
  // A paste into an empty paragraph keeps the alignment of the source's first block.
  const empty = await openPasteEditor({ paragraphs: [""], clipboard: systemClipboard({ "text/html": RICH, "text/plain": "x" }) });
  empty.caretAt(empty.blocks()[0], 0);
  empty.userClick(studioItem(empty.document, "paste-keep-source"));
  await flushAsyncTurns(24);
  assert.match(empty.blocks().map(shape).join(""), /al:center/);
});

test("서식 병합 keeps the emphasis and the link and takes off the size, the color, the font and the alignment", async () => {
  const t = await openWith({ "text/html": RICH, "text/plain": "x" });
  await t.run("paste-merge");
  assert.equal(t.editor.textContent, "앞굵게 기울임 초록 링크뒤");
  const html = t.blocks().map(shape).join("");
  assert.match(html, /\(b\)/, "bold stays");
  assert.match(html, /\(i\)/, "italic stays");
  assert.match(html, /@https:\/\/example\.com\/a/, "the link stays");
  assert.ok(!/c[0-9a-f]{6}/i.test(html), "no color: " + html);
  assert.ok(!/s\d+/.test(html), "no size: " + html);
  assert.ok(!/al:/.test(html), "no alignment: " + html);
  for (const el of allElements(t.editor)) assert.ok(!el.dataset?.eoFont && !el.dataset?.eoColor && !el.dataset?.eoSize, "no look data on " + el.tagName);
  assert.equal(t.steps(), 1);
});

test("서식 병합 makes a heading a paragraph and keeps lists and tables of the clipboard", async () => {
  const t = await openWith({ "text/html": "<h1 style=\"color:red\">제목</h1><ul><li><b>하나</b></li></ul><table><tr><td style=\"color:blue\"><i>칸</i></td></tr></table>", "text/plain": "x" });
  await t.run("paste-merge");
  assert.equal(t.editor.querySelectorAll("h1").length, 0);
  assert.equal(t.editor.querySelectorAll("ul li").length, 1);
  assert.equal(t.editor.querySelectorAll("table td").length, 1);
  assert.ok(!/c[0-9a-f]{6}/i.test(t.blocks().map(shape).join("")));
  const model = t.host.__EASYOFFICE_DOC_PASTE_MODEL__;
  const input = [{ type: "text", tag: "h2", list: null, align: "center", runs: [{ text: "a", fmt: { bold: true, color: "FF0000", size: 40 }, href: null }, { br: true }] }];
  const snapshot = JSON.stringify(input);
  const out = model.mergeFormatting(input);
  assert.equal(JSON.stringify(input), snapshot, "the input model is not changed");
  assert.deepEqual([out[0].tag, out[0].align, out[0].runs[0].fmt, out[0].runs[1]], ["p", null, { bold: true }, { br: true }]);
});

test("서식 병합 and 원본 서식 유지 with only text on the clipboard paste the text", async () => {
  for (const cmd of ["paste-merge", "paste-keep-source"]) {
    const t = await openWith({ "text/plain": "글자" });
    await t.run(cmd);
    assert.equal(t.editor.textContent, "앞글자뒤", cmd);
  }
});

test("그림 pastes the picture of the clipboard", async () => {
  const t = await openWith({ "image/png": makeTestPng(9, 5) });
  await t.run("paste-picture");
  assert.equal(t.editor.querySelectorAll("img.doc-inline-image").length, 1);
  assert.equal(t.steps(), 1);
});

test("그림 takes the pictures of the HTML and leaves its text out, and refuses an address outside", async () => {
  const t = await openWith({ "text/html": `<p>글</p><img src="data:image/png;base64,${PNG_1x1}"><img src="https://evil.example/a.png"><table><tr><td><img src="data:image/png;base64,${PNG_1x1}"></td></tr></table>`, "text/plain": "글" });
  await t.run("paste-picture");
  assert.equal(t.editor.querySelectorAll("img").length, 2, "the two pictures that are data");
  assert.equal(t.editor.textContent.includes("글"), false, "the text is not pasted");
  assertCleanTree(t.editor);
  const none = await openWith({ "text/html": '<p>글</p><img src="https://evil.example/a.png">', "text/plain": "글" });
  await none.run("paste-picture");
  assert.equal(none.editor.querySelectorAll("img").length, 0);
  assert.equal(none.feedback(), "그림으로 붙여넣을 내용이 없습니다");
  const textOnly = await openWith({ "text/plain": "글" });
  await textOnly.run("paste-picture");
  assert.equal(textOnly.feedback(), "그림으로 붙여넣을 내용이 없습니다");
  assert.equal(textOnly.editor.textContent, "앞뒤");
});

test("a picture that is over the size limit is refused with the picture's own message", async () => {
  const huge = { size: 33 * 1024 * 1024, type: "image/png", arrayBuffer: async () => new ArrayBuffer(8) };
  const t = await openWith({ "image/png": huge });
  await t.run("paste-picture");
  assert.equal(t.editor.querySelectorAll("img").length, 0);
  assert.match(t.feedback(), /최대 32 MiB/);
});

test("선택하여 붙여넣기 lists the formats the clipboard holds and pastes the one that is picked", async () => {
  const entries = { "text/html": RICH, "text/plain": "굵게 기울임 초록 링크", "image/png": makeTestPng(4, 4) };
  const t = await openWith(entries);
  await t.run("paste-special");
  const dialog = t.document.getElementById("doc-paste-special-dialog");
  assert.equal(dialog.open, true);
  const options = () => Array.from(t.document.getElementById("doc-ps-format").querySelectorAll("option"), (o) => o.textContent);
  assert.deepEqual(options(), ["HTML 형식", "서식 없는 텍스트", "그림"]);
  t.document.getElementById("doc-ps-format").value = "text";
  t.userClick(t.document.getElementById("btn-doc-ps-ok"));
  await flushAsyncTurns(24);
  assert.equal(dialog.open, false);
  assert.equal(t.editor.textContent, "앞굵게 기울임 초록 링크뒤");
  assert.equal(t.editor.querySelector("b, strong, a"), null, "no look of the source");
  assert.equal(t.steps(), 1);
  // 그림 of the same clipboard
  caretInLastText(t);
  await t.run("paste-special");
  t.document.getElementById("doc-ps-format").value = "picture";
  t.userClick(t.document.getElementById("btn-doc-ps-ok"));
  await flushAsyncTurns(24);
  assert.equal(t.editor.querySelectorAll("img.doc-inline-image").length, 1);
  // HTML 형식
  caretInLastText(t);
  await t.run("paste-special");
  t.document.getElementById("doc-ps-format").value = "html";
  t.userClick(t.document.getElementById("btn-doc-ps-ok"));
  await flushAsyncTurns(24);
  assert.match(t.blocks().map(shape).join(""), /@https:\/\/example\.com\/a/);
});

test("선택하여 붙여넣기 lists only what is there, and says so when nothing is", async () => {
  const text = await openWith({ "text/plain": "글" });
  await text.run("paste-special");
  assert.deepEqual(Array.from(text.document.getElementById("doc-ps-format").querySelectorAll("option"), (o) => o.textContent), ["서식 없는 텍스트"]);
  const html = await openWith({ "text/html": "<p>글</p>", "text/plain": "글" });
  await html.run("paste-special");
  assert.deepEqual(Array.from(html.document.getElementById("doc-ps-format").querySelectorAll("option"), (o) => o.textContent), ["HTML 형식", "서식 없는 텍스트"]);
  const outside = await openWith({ "text/html": '<p>글</p><img src="https://evil.example/a.png">', "text/plain": "글" });
  await outside.run("paste-special");
  assert.deepEqual(Array.from(outside.document.getElementById("doc-ps-format").querySelectorAll("option"), (o) => o.textContent), ["HTML 형식", "서식 없는 텍스트"], "a picture at an outside address is not a picture of the clipboard");
  const inside = await openWith({ "text/html": `<p>글</p><img src="data:image/png;base64,${PNG_1x1}">`, "text/plain": "글" });
  await inside.run("paste-special");
  assert.deepEqual(Array.from(inside.document.getElementById("doc-ps-format").querySelectorAll("option"), (o) => o.textContent), ["HTML 형식", "서식 없는 텍스트", "그림"]);
  const empty = await openWith({});
  await empty.run("paste-special");
  assert.equal(empty.document.getElementById("doc-paste-special-dialog").open, false);
  assert.equal(empty.feedback(), "붙일 클립보드 내용이 없습니다");
});

test("선택하여 붙여넣기 with the cancel button pastes nothing", async () => {
  const t = await openWith({ "text/plain": "글" });
  await t.run("paste-special");
  t.userClick(t.document.getElementById("doc-paste-special-dialog").querySelector("[data-dialog-close]:not(.dialog-close)"));
  await flushAsyncTurns(10);
  assert.equal(t.editor.textContent, "앞뒤");
});

test("Ctrl+Alt+V in the editor opens 선택하여 붙여넣기", async () => {
  const t = await openWith({ "text/plain": "글" });
  const press = (extra) => {
    const ev = { type: "keydown", key: "v", code: "KeyV", ctrlKey: true, altKey: true, shiftKey: false, target: t.editor, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, ...extra };
    t.document.dispatchEvent(ev);
    return ev;
  };
  assert.equal(press({ shiftKey: true }).defaultPrevented, false, "Ctrl+Alt+Shift+V is another key");
  assert.equal(press({ target: t.document.body }).defaultPrevented, false, "outside the editor it is not taken");
  assert.equal(press({}).defaultPrevented, true);
  await flushAsyncTurns(24);
  assert.equal(t.document.getElementById("doc-paste-special-dialog").open, true);
});

// The list of hostile inputs of `test-webui-doc-paste-hostile.mjs`, through every new path.
const HOSTILE = [
  "<p onclick=\"alert(1)\" onmouseover=alert(2)>본문<script>alert('s')</script></p>",
  "<img src=x onerror=alert(3)><img src=\"javascript:alert(4)\" onload=alert(5)>",
  "<svg onload=alert(6)><script>alert(7)</script><a href=javascript:alert(8)>svg</a></svg>",
  "<iframe src=\"javascript:alert(9)\"></iframe><object data=\"x\"></object><embed src=\"y\"><applet code=z></applet>",
  "<form action=\"https://evil.example\"><input autofocus onfocus=alert(10) value=v><button onclick=alert(11)>b</button><textarea>t</textarea></form>",
  "<a href=\"javascript:alert(12)\" onclick=alert(13) target=_blank>링크</a><a href=\"JaVaScRiPt:alert(14)\">링크2</a><a href=\"data:text/html,<script>alert(15)</script>\">링크3</a>",
  "<math><mi xlink:href=javascript:alert(16)>x</mi></math><link rel=stylesheet href=//evil.example/a.css><base href=//evil.example/><meta http-equiv=refresh content=0>",
  "<div style=\"background:url(javascript:alert(17));width:expression(alert(18));color:#00f\">스타일</div>",
  "<template><p>템플릿</p></template><noscript><p>노스크립트</p></noscript><video src=v onerror=alert(19)></video>",
  "<style>@import url(//evil.example/x.css);p{background:url(javascript:alert(20))}</style>",
  "<!--<img src=x onerror=alert(21)>--><![if !supportLists]><script>alert(22)</script><![endif]>",
  "<scr<script>ipt>alert(23)</scr</script>ipt><img src=\"data:image/svg+xml;base64,PHN2ZyBvbmxvYWQ9YWxlcnQoMSk+\"><img src=\"data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==\">",
  "<p style=\"background-image:url('https://evil.example/track.gif')\" data-eo-hf=\"header\" contenteditable=\"false\" id=\"doc-editor\">속성</p>",
];

test("hostile clipboard HTML leaves nothing in the editor through 서식 병합, 그림 and 선택하여 붙여넣기", async () => {
  const html = HOSTILE.join("") + `<img src="data:image/png;base64,${PNG_1x1}">`;
  for (const [label, drive] of [
    ["서식 병합", (t) => t.run("paste-merge")],
    ["원본 서식 유지", (t) => t.run("paste-keep-source")],
    ["그림", (t) => t.run("paste-picture")],
    ["선택하여 붙여넣기 HTML", async (t) => {
      await t.run("paste-special");
      t.document.getElementById("doc-ps-format").value = "html";
      t.userClick(t.document.getElementById("btn-doc-ps-ok"));
      await flushAsyncTurns(24);
    }],
    ["선택하여 붙여넣기 그림", async (t) => {
      await t.run("paste-special");
      t.document.getElementById("doc-ps-format").value = "picture";
      t.userClick(t.document.getElementById("btn-doc-ps-ok"));
      await flushAsyncTurns(24);
    }],
  ]) {
    const t = await openWith({ "text/html": html, "text/plain": "x" });
    await drive(t);
    assertCleanTree(t.editor);
    const text = t.editor.textContent;
    for (const bad of ["alert", "evil.example", "템플릿", "노스크립트", "javascript"]) assert.ok(!text.includes(bad), `${label}: ${bad} in ${text}`);
    assert.equal(t.editor.querySelectorAll("a").length, 0, `${label}: no address passed the policy`);
    assert.equal(t.document.getElementById("doc-editor"), t.editor, label + ": the pasted id did not take the editor's");
    for (const img of t.editor.querySelectorAll("img")) assert.match(img.getAttribute("src"), /^(?:blob:|data:image\/png)/, label);
  }
});

test("HTML over the limit is refused as a whole and the text goes in instead, in every option", async () => {
  const big = "<p>" + "가".repeat(4 * 1024 * 1024 + 10) + "</p>";
  for (const cmd of ["paste-merge", "paste-keep-source"]) {
    const t = await openWith({ "text/html": big, "text/plain": "대신" });
    await t.run(cmd);
    assert.equal(t.editor.textContent, "앞대신뒤", cmd);
  }
  const picture = await openWith({ "text/html": big.replace("<p>", "<p><img src=\"data:image/png;base64," + PNG_1x1 + "\">"), "text/plain": "대신" });
  await picture.run("paste-picture");
  assert.equal(picture.editor.querySelectorAll("img").length, 0, "no picture is taken out of an over-limit HTML");
  const sizeLie = await openWith({ "text/html": { size: 13 * 1024 * 1024 + 1, type: "text/html", text: async () => "<p>x</p>" }, "text/plain": "대신" });
  await sizeLie.run("paste-merge");
  assert.equal(sizeLie.editor.textContent, "앞대신뒤", "a blob over the size limit is not even read");
});

test("a clipboard that cannot be read gives the message of the plain paste", async () => {
  const t = await openWith({});
  t.sys.read = async () => {
    throw new Error("NotAllowedError");
  };
  for (const cmd of ["paste-merge", "paste-picture"]) {
    await t.run(cmd);
    assert.equal(t.editor.textContent, "앞뒤");
  }
  assert.equal(t.feedback(), "그림으로 붙여넣을 내용이 없습니다");
});

// The characters the page's text scans read while `run` works: a regex `exec` counts from its start (the `lastIndex` of a global one)
// to where it stopped, `indexOf` from its start to the hit, and `slice` the characters it copies. Not a clock, so a loaded runner
// does not move it; a rescan of the whole text for every tag shows up as a count many times the text.
function scannedCharacters(run) {
  const { exec } = RegExp.prototype;
  const { indexOf, slice } = String.prototype;
  let total = 0;
  RegExp.prototype.exec = function (input) {
    const from = this.global || this.sticky ? this.lastIndex : 0;
    const found = exec.call(this, input);
    total += (found ? found.index + found[0].length : String(input).length) - from;
    return found;
  };
  String.prototype.indexOf = function (needle, from = 0) {
    const at = indexOf.call(this, needle, from);
    total += (at < 0 ? this.length : at) - from;
    return at;
  };
  String.prototype.slice = function (from, to) {
    const out = slice.call(this, from, to);
    total += out.length;
    return out;
  };
  try {
    run();
  } finally {
    RegExp.prototype.exec = exec;
    String.prototype.indexOf = indexOf;
    String.prototype.slice = slice;
  }
  return total;
}

test("the list of formats looks at a hostile HTML of the size limit in linear time (tags with no end, repeated starts)", async () => {
  const t = await openWith({});
  const special = t.host.__EASYOFFICE_DOC_PASTE_SPECIAL__;
  const limit = t.host.__EASYOFFICE_DOC_PASTE_MODEL__.LIMITS.MAX_HTML_CHARS;
  const api = { htmlUsable: (found) => Boolean(found.html) && found.html.length <= limit };
  for (const piece of ["<img ", "<img src=", "<img src= ", "src ", "<img " + " ".repeat(64) + "src", "<img src=data:image/png ", "<img>"]) {
    const html = piece.repeat(Math.floor(limit / piece.length));
    const scanned = scannedCharacters(() => special.availableFormats({ html, text: "", rtf: "", image: null }, api));
    // Two tag lists (`hasDataPicture`, `needsAsyncImagePrep`), each a pass over the text plus a few reads of every short tag: the worst
    // piece (`<img>`) measures about 7 times the text, a rescan of the text for each tag would be thousands of times.
    assert.ok(scanned <= 16 * html.length,`${JSON.stringify(piece)} scanned ${scanned} characters of ${html.length}`);
  }
});
