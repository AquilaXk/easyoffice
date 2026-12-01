import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";

const byId = (h, id) => h.document.getElementById(id);

test("DOC 문서 비교 opens via native menu, sends IPC payload, renders diff lines, and filters unchanged rows", async () => {
  const requests = [];
  const h = await createWorkspaceHarness({
    search: "?module=DOC&win=w-doc-compare",
    tauriInvoke: async (command, args) => {
      if (command === "get_workspace_bootstrap") {
        return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      }
      if (command === "run_smart_assistant") {
        const parsed = JSON.parse(args.payload);
        requests.push(parsed);
        return JSON.stringify({
          status: "OK",
          truncated: false,
          maxParagraphs: 512,
          beforeCount: parsed.before.length,
          afterCount: 3,
          warning: "",
          summary: { unchanged: 1, removed: 1, added: 1 },
          lines: [
            { kind: "unchanged", text: "공통 문단" },
            { kind: "removed", text: "이전 문단" },
            { kind: "added", text: "새 문단" },
          ],
        });
      }
      return null;
    },
  });
  await flushAsyncTurns(10);

  const editor = byId(h, "doc-editor");
  while (editor.firstChild) editor.removeChild(editor.firstChild);
  for (const text of ["공통 문단", "이전 문단"]) {
    const p = h.document.createElement("p");
    p.textContent = text;
    editor.appendChild(p);
  }

  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("tool:doc-compare"), true);
  assert.equal(byId(h, "doc-compare-dialog").open, true);

  await h.host.__EASYOFFICE_DOC_COMPARE__.compareBytes("rev2.docx", new Uint8Array([0x50, 0x4b, 0x03, 0x04]));
  assert.equal(requests.length, 1);
  assert.equal(requests[0].action, "compare_documents");
  assert.deepEqual(requests[0].before, ["공통 문단", "이전 문단"]);
  assert.equal(requests[0].afterFileName, "rev2.docx");
  assert.equal(byId(h, "doc-compare-filename").textContent, "rev2.docx");
  assert.equal(byId(h, "doc-compare-summary").textContent, "추가 1 · 삭제 1 · 동일 1");
  assert.equal(byId(h, "doc-compare-list").children.length, 3);

  const onlyBox = byId(h, "doc-compare-only-changes");
  onlyBox.checked = true;
  onlyBox.dispatchEvent({ type: "change" });
  assert.equal(byId(h, "doc-compare-list").children.length, 2);
  assert.equal(byId(h, "doc-compare-list").children[0].dataset.diffKind, "removed");
  assert.equal(byId(h, "doc-compare-list").children[1].dataset.diffKind, "added");
});

test("DOC 문서 비교 displays >512 cap warning, Fail-Closed errors, and stays disabled in Pages flavor", async () => {
  let failNext = false;
  const h = await createWorkspaceHarness({
    search: "?module=DOC&win=w-doc-compare-warn",
    tauriInvoke: async (command) => {
      if (command === "get_workspace_bootstrap") {
        return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      }
      if (command === "run_smart_assistant") {
        if (failNext) throw new Error("문서 비교는 워드·한글·텍스트 계열 문서만 지원합니다.");
        return JSON.stringify({
          status: "OK",
          truncated: true,
          maxParagraphs: 512,
          beforeCount: 600,
          afterCount: 550,
          warning: "문단이 512개를 넘어 앞 512개 문단만 비교했습니다(현재 문서 600개, 비교 문서 550개).",
          summary: { unchanged: 512, removed: 0, added: 0 },
          lines: [{ kind: "unchanged", text: "문단 1" }],
        });
      }
      return null;
    },
  });
  await flushAsyncTurns(10);

  h.host.__EASYOFFICE_NATIVE_MENU__("tool:doc-compare");
  await h.host.__EASYOFFICE_DOC_COMPARE__.compareBytes("big.docx", new Uint8Array([1, 2, 3]));
  assert.ok(byId(h, "doc-compare-status").textContent.includes("512"));

  // Empty file rejected Fail-Closed before IPC.
  await h.host.__EASYOFFICE_DOC_COMPARE__.compareBytes("empty.docx", new Uint8Array([]));
  assert.ok(byId(h, "doc-compare-status").textContent.includes("빈 파일"));

  // IPC error displayed cleanly.
  failNext = true;
  await h.host.__EASYOFFICE_DOC_COMPARE__.compareBytes("book.xlsx", new Uint8Array([1, 2, 3]));
  assert.ok(byId(h, "doc-compare-status").textContent.includes("워드·한글·텍스트"));

  // Pages flavor does not open DOC compare dialog.
  byId(h, "doc-compare-dialog").close();
  byId(h, "doc-editor").dataset.eoDocFlavor = "pages";
  h.host.__EASYOFFICE_NATIVE_MENU__("tool:doc-compare");
  assert.equal(byId(h, "doc-compare-dialog").open, false);
});

test("DOC compare extracts <div> and mixed <p>+<div> blocks, preserves #smart-summary-output on failure, pre-checks file.size, and ignores stale async responses", async () => {
  let resolveFirst;
  let callIndex = 0;
  const h = await createWorkspaceHarness({
    search: "?module=DOC&win=w-doc-cmp-reg",
    tauriInvoke: async (command, args) => {
      if (command === "get_workspace_bootstrap") {
        return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      }
      if (command === "run_smart_assistant") {
        const body = JSON.parse(args.payload);
        if (body.action !== "compare_documents") return null;
        callIndex += 1;
        if (callIndex === 1) throw new Error("지원하지 않는 파일");
        if (callIndex === 2) {
          return new Promise((resolve) => { resolveFirst = resolve; });
        }
        return JSON.stringify({
          status: "OK", truncated: false, maxParagraphs: 512, beforeCount: 1, afterCount: 1, warning: "",
          summary: { unchanged: 1, removed: 0, added: 0 },
          lines: [{ kind: "unchanged", text: "최신 결과" }],
        });
      }
      return null;
    },
  });
  await flushAsyncTurns(10);

  const cmp = h.host.__EASYOFFICE_DOC_COMPARE__;
  const ed = byId(h, "doc-editor");
  // Leaf <div> paragraphs (contenteditable Enter) and mixed <p>+<div>.
  while (ed.firstChild) ed.removeChild(ed.firstChild);
  const d1 = h.document.createElement("div"); d1.textContent = "첫 줄";
  const d2 = h.document.createElement("div"); d2.textContent = "둘째 줄";
  const tb = h.document.createElement("div"); tb.className = "doc-table-toolbar"; tb.textContent = "도구";
  for (const n of [d1, d2, tb]) ed.appendChild(n);
  assert.deepEqual(cmp.extractParagraphs(ed), ["첫 줄", "둘째 줄"]);

  while (ed.firstChild) ed.removeChild(ed.firstChild);
  const p1 = h.document.createElement("p"); p1.textContent = "머리말";
  const d3 = h.document.createElement("div"); d3.textContent = "입력 문단";
  ed.appendChild(p1);
  ed.appendChild(d3);
  assert.deepEqual(cmp.extractParagraphs(ed), ["머리말", "입력 문단"]);

  // Failure must NOT overwrite #smart-summary-output.
  const summaryOut = byId(h, "smart-summary-output");
  if (summaryOut) summaryOut.textContent = "기존 요약";
  h.host.__EASYOFFICE_NATIVE_MENU__("tool:doc-compare");
  await cmp.compareBytes("bad.xlsx", new Uint8Array([1, 2, 3]));
  assert.ok(byId(h, "doc-compare-status").textContent.includes("지원하지 않는"));
  if (summaryOut) assert.equal(summaryOut.textContent, "기존 요약");

  // File size > 10 MiB rejected before arrayBuffer() is even called.
  const input = byId(h, "doc-compare-file-input");
  let readCalled = false;
  input.files = [{ name: "huge.docx", size: 11 * 1024 * 1024, arrayBuffer: async () => { readCalled = true; return new ArrayBuffer(0); } }];
  input.dispatchEvent({ type: "change", target: input });
  await flushAsyncTurns(4);
  assert.equal(readCalled, false);
  assert.ok(byId(h, "doc-compare-status").textContent.includes("10 MiB"));

  // Stale response from an earlier slow request must not overwrite a newer result.
  const slowPromise = cmp.compareBytes("slow.docx", new Uint8Array([1, 2]));
  await cmp.compareBytes("fast.docx", new Uint8Array([3, 4]));
  assert.equal(byId(h, "doc-compare-list").textContent.includes("최신 결과"), true);
  resolveFirst(JSON.stringify({
    status: "OK", truncated: false, maxParagraphs: 512, beforeCount: 1, afterCount: 1, warning: "",
    summary: { unchanged: 0, removed: 1, added: 0 },
    lines: [{ kind: "removed", text: "오래된 결과" }],
  }));
  await slowPromise;
  assert.equal(byId(h, "doc-compare-list").textContent.includes("최신 결과"), true);
  assert.equal(byId(h, "doc-compare-list").textContent.includes("오래된 결과"), false);
});
