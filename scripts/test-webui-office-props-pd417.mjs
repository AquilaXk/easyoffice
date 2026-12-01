import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";

const byId = (h, id) => h.document.getElementById(id);

function fillProps(h, values) {
  for (const [k, v] of Object.entries(values)) {
    byId(h, "doc-prop-" + k).value = v;
  }
  h.userClick(byId(h, "btn-doc-prop-ok"));
}

test("SHEET 문서 속성 dialog updates save payload, supports 1-step undo/redo, and opens from native menu", async () => {
  const saves = [];
  const h = await createWorkspaceHarness({
    search: "?module=SHEET&win=w-sheet-props",
    tauriInvoke: async (command, args) => {
      if (command === "get_workspace_bootstrap") return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      if (command === "convert_document_format") {
        saves.push(JSON.parse(args.payload));
        return JSON.stringify({ status: "OK", convertedBase64: "UEs=", targetFormat: "xlsx", specification: "XLSX" });
      }
      return null;
    },
  });
  await flushAsyncTurns(10);

  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("file:doc-properties"), true);
  assert.equal(byId(h, "doc-properties-dialog").open, true);
  assert.equal(byId(h, "doc-properties-dialog").dataset.eoOwner, "sheet");

  fillProps(h, { title: "매출표", subject: "2026년", author: "홍길동", keywords: "매출, 분기", comments: "최종본" });
  assert.equal(byId(h, "doc-properties-dialog").open, false);
  assert.deepEqual(h.host.__EASYOFFICE_OFFICE_PROPS__.getSheet(), {
    title: "매출표", subject: "2026년", author: "홍길동", keywords: "매출, 분기", comments: "최종본",
  });

  // Trigger structured save to verify `properties` travels in the payload.
  h.userClick(h.document.querySelector('.md-item[data-export-format="xlsx"]'));
  await flushAsyncTurns(10);
  const sheetSave = saves.find((s) => Array.isArray(s.sheets));
  assert.ok(sheetSave, "expected structured sheet save payload");
  assert.deepEqual(sheetSave.properties, {
    title: "매출표", subject: "2026년", author: "홍길동", keywords: "매출, 분기", comments: "최종본",
  });

  // Undo restores empty properties in 1 step; redo brings them back.
  h.userClick(h.document.querySelector('.md-item[data-studio-menu-cmd="studio-undo"]'));
  await flushAsyncTurns(10);
  assert.equal(h.host.__EASYOFFICE_OFFICE_PROPS__.getSheet(), null);

  h.userClick(h.document.querySelector('.md-item[data-studio-menu-cmd="studio-redo"]'));
  await flushAsyncTurns(10);
  assert.equal(h.host.__EASYOFFICE_OFFICE_PROPS__.getSheet()?.author, "홍길동");
});

test("SLIDE 문서 속성 dialog updates deck save payload, supports 1-step undo/redo, and opens from native menu", async () => {
  const saves = [];
  const h = await createWorkspaceHarness({
    search: "?module=SLIDE&win=w-slide-props",
    tauriInvoke: async (command, args) => {
      if (command === "get_workspace_bootstrap") return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      if (command === "convert_document_format") {
        saves.push(JSON.parse(args.payload));
        return JSON.stringify({ status: "OK", convertedBase64: "UEs=", targetFormat: "pptx", specification: "PPTX" });
      }
      return null;
    },
  });
  await flushAsyncTurns(10);

  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("file:doc-properties"), true);
  assert.equal(byId(h, "doc-properties-dialog").open, true);
  assert.equal(byId(h, "doc-properties-dialog").dataset.eoOwner, "slide");

  fillProps(h, { title: "제품 발표", subject: "로드맵", author: "이영희", keywords: "슬라이드", comments: "초안" });
  assert.equal(byId(h, "doc-properties-dialog").open, false);

  const lastSlideSave = () => saves.filter((s) => Array.isArray(s.slides)).at(-1);

  h.userClick(h.document.querySelector('.md-item[data-export-format="pptx"]'));
  await flushAsyncTurns(10);
  const slideSave = lastSlideSave();
  assert.ok(slideSave, "expected structured slide save payload");
  assert.deepEqual(slideSave.properties, {
    title: "제품 발표", subject: "로드맵", author: "이영희", keywords: "슬라이드", comments: "초안",
  });

  // Undo clears properties on the deck; redo restores them.
  h.userClick(h.document.querySelector('.md-item[data-studio-menu-cmd="studio-undo"]'));
  await flushAsyncTurns(10);
  h.userClick(h.document.querySelector('.md-item[data-export-format="pptx"]'));
  await flushAsyncTurns(10);
  assert.equal(lastSlideSave()?.properties, undefined);

  h.userClick(h.document.querySelector('.md-item[data-studio-menu-cmd="studio-redo"]'));
  await flushAsyncTurns(10);
  h.userClick(h.document.querySelector('.md-item[data-export-format="pptx"]'));
  await flushAsyncTurns(10);
  assert.equal(lastSlideSave()?.properties?.author, "이영희");
});

test("office-props normalizer strips control chars, preserves comment newlines, and clamps UTF-8 to 1024 bytes", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SHEET&win=w-props-norm" });
  await flushAsyncTurns(5);
  const { normalize, MAX_BYTES } = h.host.__EASYOFFICE_OFFICE_PROPS__;
  assert.equal(normalize(null), null);
  assert.equal(normalize([]), null);
  assert.equal(normalize({ title: "   \u0000\u0007  " }), null);

  const huge = "가".repeat(600);
  const res = normalize({
    title: "제목\u0000\n줄바꿈" + huge,
    author: "작성자\u001b",
    comments: "첫줄\n둘째줄\u0000",
  });
  assert.ok(new TextEncoder().encode(res.title).length <= MAX_BYTES);
  assert.equal(res.title.includes("\n"), false);
  assert.equal(res.author, "작성자");
  assert.equal(res.comments, "첫줄\n둘째줄");

  // Surrogate pairs crossing the 1024-byte UTF-8 boundary must never leave a lone surrogate.
  const emojiOver = "a".repeat(1022) + "😀😀";
  const clamped = normalize({ title: emojiOver });
  assert.equal(new TextEncoder().encode(clamped.title).length, 1022);
  assert.equal(clamped.title.isWellFormed ? clamped.title.isWellFormed() : true, true);
  const exactEmoji = "😀".repeat(256); // 256 * 4 = 1024 bytes exact
  assert.equal(normalize({ title: exactEmoji + "😀" }).title, exactEmoji);
});
