import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem } from "./test-support/modules.mjs";
import { build, createSelection, p, rangeOf } from "./test-support/doc-run-harness.mjs";

// The Pages window's 섹션 나누기, 마스크 편집·마스크 해제·원본 크기, 페이지 썸네일 and 템플릿으로 별도 저장 (PD-453).

const EMU_PER_PX = 9525;

function pngBytes(width, height) {
  const out = new Uint8Array(57);
  const view = new DataView(out.buffer);
  out.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a], 0);
  view.setUint32(8, 13, false);
  out.set([0x49, 0x48, 0x44, 0x52], 12);
  view.setUint32(16, width, false);
  view.setUint32(20, height, false);
  out.set([8, 2, 0, 0, 0], 24);
  out.set([0x49, 0x44, 0x41, 0x54], 37);
  out.set([0x49, 0x45, 0x4e, 0x44], 49);
  view.setUint32(53, 0xae426082, false);
  return out;
}

async function openPages(width = 100, height = 50) {
  const selection = createSelection();
  const h = await createWorkspaceHarness({ selection, search: "?module=DOC&win=w-pd453" });
  await flushAsyncTurns(10);
  const editor = h.document.getElementById("doc-editor");
  editor.dataset.eoDocFlavor = "pages";
  h.document.defaultView.__EASYOFFICE_ACTIVATE_MODULE__("DOC");
  editor.replaceChildren();
  const para = build(h.document, editor, p("본문 글"));
  selection.addRange(rangeOf(para, 1, para, 1));
  h.host.__EASYOFFICE_DOC_IMAGE_API__.insertImageBytes(pngBytes(width, height), "도표.png");
  const img = editor.querySelector("img.doc-inline-image");
  assert.ok(img, "a picture to work on");
  return { ...h, editor, img, para, selection };
}

const byId = (h, id) => h.document.getElementById(id);
const click = (img) => img.dispatchEvent({ type: "click", target: img });
const run = async (h, cmd) => {
  h.userClick(studioItem(h.document, cmd));
  await flushAsyncTurns(8);
};
const saved = (h) => h.host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(h.editor).find((b) => b.type === "image");
const feedback = (h) => byId(h, "status-command-feedback").textContent;
const setCrop = (h, img, crop) => {
  const model = h.host.__EASYOFFICE_DOC_WORD_MODEL__;
  h.host.__EASYOFFICE_DOC_WORD_IMAGE__.applyLayout(img, { ...model.imageLayoutOf(img), crop });
};

test("마스크 편집 turns the edge handles on and off, as 자르기 does", async () => {
  const h = await openPages();
  click(h.img);
  const frame = byId(h, "doc-image-resizer");
  await run(h, "image-mask-edit");
  assert.equal(frame.classList.contains("is-cropping"), true);
  assert.equal(feedback(h), "마스크 편집: 가장자리 핸들을 끌어 가립니다");
  await run(h, "image-mask-edit");
  assert.equal(frame.classList.contains("is-cropping"), false);
});

test("마스크 해제 takes the mask off in one undo step, and says so when there is none", async () => {
  const h = await openPages();
  click(h.img);
  await run(h, "image-mask-remove");
  assert.equal(feedback(h), "가린 부분이 없습니다");
  setCrop(h, h.img, { left: 10000, top: 0, right: 20000, bottom: 5000 });
  assert.equal(h.img.dataset.eoImageCrop, "10000,0,20000,5000");
  await run(h, "image-mask-remove");
  assert.equal(h.img.dataset.eoImageCrop, undefined);
  assert.equal(saved(h).crop, undefined);
  assert.equal(feedback(h), "마스크 해제");
  h.sandbox.dispatchWindowKeydown({ key: "z", ctrlKey: true });
  await flushAsyncTurns(20);
  assert.equal(h.editor.querySelector("img.doc-inline-image").dataset.eoImageCrop, "10000,0,20000,5000");
});

test("원본 크기 gives the picture the pixel size of its file, and refuses a size past the range", async () => {
  const h = await openPages(120, 60);
  click(h.img);
  h.img.dataset.eoImageWidthEmu = String(10 * EMU_PER_PX);
  h.img.dataset.eoImageHeightEmu = String(5 * EMU_PER_PX);
  h.img.style.width = "10px";
  h.img.style.height = "5px";
  await run(h, "image-original-size");
  assert.equal(h.img.dataset.eoImageWidthEmu, String(120 * EMU_PER_PX));
  assert.equal(h.img.dataset.eoImageHeightEmu, String(60 * EMU_PER_PX));
  assert.equal(h.img.style.width, "120px");
  assert.equal(feedback(h), "원본 크기");

  const wide = await openPages(3000, 100);
  click(wide.img);
  const before = wide.img.dataset.eoImageWidthEmu;
  await run(wide, "image-original-size");
  assert.equal(wide.img.dataset.eoImageWidthEmu, before, "a 3000 px picture is 794 mm wide, past the 500 mm range");
  assert.match(feedback(wide), /적용하지 않았습니다/);
});

test("원본 크기 keeps the mask as the part of the picture it hides", async () => {
  const h = await openPages(120, 60);
  click(h.img);
  setCrop(h, h.img, { left: 10000, top: 0, right: 20000, bottom: 5000 });
  h.img.dataset.eoImageWidthEmu = String(10 * EMU_PER_PX);
  await run(h, "image-original-size");
  assert.equal(h.img.dataset.eoImageWidthEmu, String(120 * EMU_PER_PX));
  assert.equal(h.img.dataset.eoImageCrop, "10000,0,20000,5000", "the same part stays hidden");
  assert.equal(feedback(h), "원본 크기 (마스크 비율 유지)");
});

test("페이지 썸네일 and 템플릿으로 별도 저장 do nothing outside the Pages window (the command search reaches them)", async () => {
  const h = await openPages();
  h.editor.dataset.eoDocFlavor = "";
  let builds = 0;
  h.host.__EASYOFFICE_OFFICE_PRINT__.buildPreview = async () => {
    builds += 1;
    return { pages: [], pageSizesMm: [], paperMm: { width: 210, height: 297 } };
  };
  const commands = h.host.__EASYOFFICE_DOC_WORD_COMMANDS__;
  const env = { editor: h.editor, document: h.document, runs: h.runs, module: "DOC" };
  for (const cmd of ["view-page-thumbnails", "pages-template-save"]) {
    assert.equal(commands.run(cmd, env), true, cmd + " is a known command");
    await flushAsyncTurns(6);
    assert.match(feedback(h), /이 창에서 쓸 수 없습니다/, cmd);
  }
  assert.equal(builds, 0, "no page node is built");
  assert.equal(byId(h, "pages-thumbs").hidden, true);
  assert.notEqual(byId(h, "pages-template-dialog").open, true);
});

test("페이지 썸네일 redraws once after the last edit: every edit restarts the wait", async () => {
  const h = await openPages();
  const { calls } = stubPreview(h, ["본문 글"]);
  Object.assign(h.host.__EASYOFFICE_DOC_PAGES__, { pageCount: () => 1, currentPage: () => 1, blockPages: () => [] });
  await run(h, "view-page-thumbnails");
  assert.equal(calls.builds, 1, "opening draws at once");
  const timers = [];
  h.host.setTimeout = (fn, ms) => (timers.push({ fn, ms, live: true }), timers.length);
  h.host.clearTimeout = (id) => {
    if (timers[id - 1]) timers[id - 1].live = false;
  };
  for (let i = 0; i < 5; i += 1) h.editor.dispatchEvent({ type: "input" });
  const waits = timers.filter((t) => t.ms === 400);
  assert.equal(waits.length, 5, "each edit sets the wait again");
  assert.deepEqual(waits.map((t) => t.live), [false, false, false, false, true], "only the last wait is left");
  waits[4].fn();
  await flushAsyncTurns(6);
  assert.equal(calls.builds, 2, "one redraw for five edits");
});

test("섹션 나누기 ends the section at the caret and starts a new one", async () => {
  const h = await openPages();
  const asked = [];
  h.host.__EASYOFFICE_DOC_PAGES__.insertSectionBreak = (kind) => (asked.push(kind), true);
  await run(h, "section-break-next-page");
  assert.deepEqual(asked, ["nextPage"], "the menu item starts the next section on the next page");
  assert.equal(feedback(h), "구역 나누기 삽입 완료");
  h.host.__EASYOFFICE_DOC_PAGES__.insertSectionBreak = () => false;
  await run(h, "section-break-next-page");
  assert.equal(feedback(h), "구역 나누기를 넣을 문단 안에 커서를 놓으세요");
});

// The print preview's pages as the test window can give them (its layout has no measures): a node per page and the paper.
function stubPreview(h, texts) {
  const nodes = texts.map((text) => {
    const page = h.document.createElement("div");
    page.className = "eo-print-page eo-print-doc-page";
    page.textContent = text;
    return page;
  });
  const calls = { builds: 0 };
  h.host.__EASYOFFICE_OFFICE_PRINT__.buildPreview = async () => {
    calls.builds += 1;
    return { pages: nodes, pageSizesMm: nodes.map(() => ({ width: 210, height: 297 })), paperMm: { width: 210, height: 297 } };
  };
  return { nodes, calls };
}

test("페이지 썸네일 shows the render of every page, shrunk, marks the caret's page and goes to a page", async () => {
  const h = await openPages();
  const pane = byId(h, "pages-thumbs");
  assert.equal(pane.hidden, true);
  const second = h.document.createElement("p");
  second.textContent = "둘째 쪽 글";
  h.editor.appendChild(second);
  const scrolled = [];
  second.scrollIntoView = (options) => scrolled.push(options);
  const { nodes } = stubPreview(h, ["본문 글", "둘째 쪽 글"]);
  Object.assign(h.host.__EASYOFFICE_DOC_PAGES__, {
    pageCount: () => 2,
    currentPage: () => 2,
    blockPages: () => [
      { el: h.para, page: 1, endPage: 1 },
      { el: second, page: 2, endPage: 2 },
    ],
  });
  await run(h, "view-page-thumbnails");
  assert.equal(pane.hidden, false);
  assert.equal(feedback(h), "페이지 썸네일 보기");
  const cards = [...byId(h, "pages-thumbs-list").children];
  assert.deepEqual(cards.map((card) => card.dataset.page), ["1", "2"]);
  const sheet = cards[0].querySelector(".pages-thumb-sheet");
  const paper = sheet.firstChild;
  assert.equal(paper.firstChild, nodes[0], "the card holds the page node of the print preview itself");
  assert.ok(nodes[0].hasAttribute("inert"), "a page node takes no caret, no link and no control");
  assert.equal(Math.round(Number.parseFloat(paper.style.width)), 794, "the paper at its own size");
  assert.match(paper.style.transform, /^scale\(0\.14/, "scaled into the box: " + paper.style.transform);
  assert.equal(Number.parseFloat(sheet.style.width), 112, "the box is the thumbnail's size");
  assert.equal(sheet.style.zoom, "", "no CSS zoom (its rectangles differ between engines, PD-456)");
  assert.equal(cards[1].getAttribute("aria-current"), "page", "the page the caret is on");
  assert.equal(cards[0].getAttribute("aria-current"), null);
  h.userClick(cards[1]);
  assert.equal(scrolled.length, 1, "a click scrolls to the first block of the page");
  h.userClick(byId(h, "btn-pages-thumbs-close"));
  assert.equal(pane.hidden, true);
  assert.equal(byId(h, "pages-thumbs-list").children.length, 0, "a closed column holds no page nodes");
});

test("페이지 썸네일 draws at most 500 pages and says so, and tells why when the pages cannot be built", async () => {
  const h = await openPages();
  const many = Array.from({ length: 503 }, (_, i) => "쪽 " + (i + 1));
  stubPreview(h, many);
  Object.assign(h.host.__EASYOFFICE_DOC_PAGES__, { pageCount: () => many.length, currentPage: () => 1, blockPages: () => [] });
  await run(h, "view-page-thumbnails");
  assert.equal(byId(h, "pages-thumbs-list").children.length, h.host.__EASYOFFICE_PAGES_THUMBS__.MAX_THUMBS);
  assert.equal(byId(h, "pages-thumbs-note").textContent, "처음 500쪽만 표시합니다 (전체 503쪽)");
  h.userClick(byId(h, "btn-pages-thumbs-close"));
  h.host.__EASYOFFICE_OFFICE_PRINT__.buildPreview = async () => {
    throw new Error("인쇄 범위가 너무 커서 한 번에 인쇄할 수 없습니다.");
  };
  await run(h, "view-page-thumbnails");
  assert.equal(byId(h, "pages-thumbs-list").children.length, 0);
  assert.equal(byId(h, "pages-thumbs-note").textContent, "인쇄 범위가 너무 커서 한 번에 인쇄할 수 없습니다.");
});

test("템플릿으로 별도 저장 asks for a name and saves the whole document as a .dotx through the export, and keeps nothing in the browser storage", async () => {
  const h = await openPages();
  const stored = [];
  h.host.localStorage = { getItem: () => null, setItem: (...args) => stored.push(args) };
  const exported = [];
  h.host.__EASYOFFICE_EXPORT_AS__ = async (ext, name) => exported.push([ext, name]);
  await run(h, "pages-template-save");
  assert.equal(byId(h, "pages-template-dialog").open, true);
  assert.equal(h.document.getElementById("btn-pages-template-add"), null, "no template kept apart from the file");
  const save = byId(h, "btn-pages-template-file");
  for (const bad of ["", "   ", "가".repeat(65)]) {
    byId(h, "pages-template-name").value = bad;
    h.userClick(save);
    await flushAsyncTurns(4);
    assert.match(byId(h, "pages-template-status").textContent, /1자 이상 64자 이하/, JSON.stringify(bad));
    assert.equal(byId(h, "pages-template-dialog").open, true);
  }
  assert.deepEqual(exported, []);
  byId(h, "pages-template-name").value = "  내 보고서  ";
  h.userClick(save);
  await flushAsyncTurns(6);
  assert.deepEqual(exported, [["dotx", "내 보고서"]]);
  assert.equal(byId(h, "pages-template-dialog").open, false);
  assert.deepEqual(stored, [], "nothing of the document goes to the browser storage");
});

test("the .dotx save is not in the export dialog's list, and a hostile file name is cleaned", async () => {
  const h = await openPages();
  const ui = h.host.__EASYOFFICE_EXPORT_UI__;
  assert.ok(!ui.formatsForModule("DOC").some((item) => item.ext === "dotx"), "the export dialog's list is unchanged");
  const clean = (raw) => ui.sanitizeBaseName(raw, "EasyOffice_문서");
  assert.equal(clean("../../etc/passwd"), "passwd");
  assert.equal(clean("a\\b\\서식.dotx"), "서식");
  assert.equal(clean("서식.dotx"), "서식", "the extension is not doubled");
  assert.equal(clean("CON"), "_CON");
  assert.equal(clean("보\u0000고\u0007서"), "보고서");
  assert.equal(clean(".."), "EasyOffice_문서");
  assert.ok(Array.from(clean("가".repeat(500))).length <= 120);
  assert.equal(clean("a:b*c?"), "a_b_c_");
});
