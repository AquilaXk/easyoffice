import test from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem } from "./test-support/modules.mjs";
import { createRunHarness, p } from "./test-support/doc-run-harness.mjs";
import { readText } from "./test-support/read-text.mjs";

// The names the windows take from the official Korean help pages (PD-440; the table is `docs/parity/`): the word processor's
// 글꼴 크기, 링크, 목차, 각주 삽입 and 미주 삽입, the spreadsheet's 셀 병합 해제, the presentation's 슬라이드 쇼 설정 and the
// 한글 window's file menu. The Pages window keeps its own words for the shared commands.

const REPO = new URL("../", import.meta.url);
const read = (rel) => readText(fileURLToPath(new URL(rel, REPO)));
const labelOf = (document, cmd) => studioItem(document, cmd)?.querySelector(".md-label")?.textContent;

async function open(flavor) {
  const h = await createRunHarness([p("가나다라")]);
  if (flavor === "pages") h.editor.dataset.eoDocFlavor = "pages";
  h.document.defaultView.__EASYOFFICE_ACTIVATE_MODULE__("DOC");
  await flushAsyncTurns(10);
  return h;
}

test("the word processor window names the size, the link, the contents and the notes as the official help does", async () => {
  const { document } = await open("word");
  assert.equal(document.getElementById("btn-size-up").getAttribute("title"), "글꼴 크기 크게");
  assert.equal(document.getElementById("btn-size-down").getAttribute("title"), "글꼴 크기 작게");
  assert.equal(document.getElementById("doc-font-size-input").getAttribute("aria-label"), "글꼴 크기");
  assert.equal(document.querySelector('#icon-toolbar [data-studio-cmd="insert-link"]').getAttribute("title"), "링크");
  assert.equal(labelOf(document, "insert-link"), "링크");
  assert.equal(labelOf(document, "doc-mod-toc"), "목차");
  assert.equal(labelOf(document, "mod-footnote"), "각주 삽입");
  assert.equal(labelOf(document, "mod-endnote"), "미주 삽입");
});

test("the Pages window keeps 각주, 미주 and 자동 목차 생성 of the reference Pages help", async () => {
  const { document } = await open("pages");
  assert.equal(labelOf(document, "doc-mod-toc"), "자동 목차 생성");
  assert.equal(labelOf(document, "mod-footnote"), "각주");
  assert.equal(labelOf(document, "mod-endnote"), "미주");
  assert.equal(document.querySelector('#icon-toolbar [data-studio-cmd="mod-footnote"]').getAttribute("title"), "각주");
});

test("the spreadsheet and the presentation menus use the official names", () => {
  const html = read("crates/easyoffice-app/ui/index.html");
  assert.match(html, /data-sheet-act="unmerge"[^>]*><span class="md-label">셀 병합 해제<\/span>/);
  assert.match(html, /data-slide-act="show-setup"[^>]*><span class="md-label">슬라이드 쇼 설정…<\/span>/);
  assert.match(html, /id="slide-show-dialog-title">슬라이드 쇼 설정</);
});

test("the 한글 window's file menu, memo and about entries use the names of the official menu", () => {
  const html = read("apps/hwp-studio/index.html");
  for (const [cmd, label] of [["new", "새 문서"], ["open", "불러오기"], ["save", "저장하기"], ["close", "문서 닫기"]]) {
    assert.match(html, new RegExp(`data-shell-cmd="${cmd}"[^>]*>(?:<span[^>]*></span>)<span class="md-label">${label}</span>`), cmd);
  }
  assert.match(html, /<span class="md-label">최근 작업 문서<\/span>/);
  assert.match(html, /<span class="md-label">한글 정보<\/span>/);
  assert.match(html, /data-i18n="command\.insert\.comment\.label">새 메모</);
  const overrides = JSON.parse(read("config/rhwp-studio-ko-overrides.json"));
  assert.equal(overrides["command.insert.comment.label"], "새 메모");
});
