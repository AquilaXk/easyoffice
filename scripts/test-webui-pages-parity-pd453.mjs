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

// A browser storage for the template store (the harness window has none).
const memoryStorage = () => {
  const map = new Map();
  return { getItem: (key) => map.get(key) ?? null, setItem: (key, value) => map.set(key, String(value)) };
};

async function openPages(width = 100, height = 50) {
  const selection = createSelection();
  const h = await createWorkspaceHarness({ selection, search: "?module=DOC&win=w-pd453" });
  h.host.localStorage ??= memoryStorage();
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

test("페이지 썸네일 opens a left column with one card per page and closes again", async () => {
  const h = await openPages();
  const pane = byId(h, "pages-thumbs");
  assert.equal(pane.hidden, true);
  // The layout pass has no measures in the test window: two pages are given, the second one holding the picture's paragraph.
  const second = h.document.createElement("p");
  second.textContent = "둘째 쪽 글";
  h.editor.appendChild(second);
  const scrolled = [];
  second.scrollIntoView = (options) => scrolled.push(options);
  Object.assign(h.host.__EASYOFFICE_DOC_PAGES__, {
    layoutNow: () => ({}),
    pageCount: () => 2,
    currentPage: () => 2,
    geometry: () => ({ width: 794, height: 1123 }),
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
  assert.equal(cards[0].querySelector(".pages-thumb-paper").textContent.includes("본문 글"), true);
  assert.equal(cards[1].querySelector(".pages-thumb-paper").textContent, "둘째 쪽 글");
  assert.equal(cards[1].getAttribute("aria-current"), "page", "the page the caret is on");
  assert.equal(cards[0].getAttribute("aria-current"), null);
  h.userClick(cards[1]);
  assert.equal(scrolled.length, 1, "a click scrolls to the first block of the page");
  h.userClick(byId(h, "btn-pages-thumbs-close"));
  assert.equal(pane.hidden, true);
});

test("템플릿으로 별도 저장 adds a template of the text and tables to the gallery, and checks its input", async () => {
  const h = await openPages();
  const templates = h.host.__EASYOFFICE_PAGES_TEMPLATES__;
  h.editor.replaceChildren();
  build(h.document, h.editor, p("제목 글"));
  const table = h.document.createElement("table");
  const tr = h.document.createElement("tr");
  const td = h.document.createElement("td");
  td.textContent = "칸";
  tr.appendChild(td);
  table.appendChild(tr);
  h.editor.appendChild(table);
  await run(h, "pages-template-save");
  assert.equal(byId(h, "pages-template-dialog").open, true);
  byId(h, "pages-template-name").value = "";
  h.userClick(byId(h, "btn-pages-template-add"));
  assert.match(byId(h, "pages-template-status").textContent, /이름은 1자 이상/);
  byId(h, "pages-template-name").value = "내 보고서";
  h.userClick(byId(h, "btn-pages-template-add"));
  await flushAsyncTurns(4);
  assert.equal(byId(h, "pages-template-dialog").open, false);
  const [mine] = templates.list();
  assert.equal(mine.name, "내 보고서");
  assert.equal(mine.category, "나의 템플릿");
  assert.deepEqual(mine.blocks, [{ tag: "p", text: "제목 글" }, { tag: "table", rows: [["칸"]] }]);
  assert.equal(templates.addTemplate("내 보고서", h.editor).error, "같은 이름의 템플릿이 있습니다");
});

test("a template the store holds with a tag or a size past the limits is left out", async () => {
  const h = await openPages();
  const templates = h.host.__EASYOFFICE_PAGES_TEMPLATES__;
  const good = { id: "a", name: "정상", blocks: [{ tag: "p", text: "글" }] };
  const bad = [
    { id: "b", name: "스크립트", blocks: [{ tag: "script", text: "x" }] },
    { id: "c", name: "긴 글", blocks: [{ tag: "p", text: "가".repeat(4001) }] },
    { id: "d", name: "", blocks: [{ tag: "p", text: "글" }] },
    { id: "e", name: "빈 표", blocks: [{ tag: "table", rows: [] }] },
  ];
  h.host.localStorage.setItem(templates.STORE_KEY, JSON.stringify([good, ...bad]));
  assert.deepEqual(templates.list().map((t) => t.name), ["정상"]);
  h.host.localStorage.setItem(templates.STORE_KEY, "{not json");
  assert.deepEqual(templates.list(), []);
  const huge = h.document.createElement("p");
  huge.textContent = "가".repeat(4001);
  h.editor.replaceChildren(huge);
  assert.match(templates.addTemplate("긴 문서", h.editor).error, /4000자/);
});
