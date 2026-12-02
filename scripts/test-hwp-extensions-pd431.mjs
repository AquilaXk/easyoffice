import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL, fileURLToPath } from "node:url";
import { stripTypeScriptTypes } from "node:module";
import { readText } from "./test-support/read-text.mjs";
import { createRunHarness, rangeOf } from "./test-support/doc-run-harness.mjs";
import { flushAsyncTurns } from "./webui-dom-harness.mjs";

const REPO = fileURLToPath(new URL("../", import.meta.url));

async function loadTs(rel) {
  const src = readText(path.join(REPO, rel));
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "eo-pd431-"));
  const file = path.join(dir, path.basename(rel).replace(/\.ts$/, ".mjs"));
  // Rewrite relative .ts imports in copied temp file to absolute paths if needed
  const resolved = src.replace(/from\s+['"](\.\.?\/[^'"]+\.ts)['"]/g, (_, spec) => {
    const abs = path.resolve(path.dirname(path.join(REPO, rel)), spec);
    return `from ${JSON.stringify(pathToFileURL(abs).href)}`;
  });
  fs.writeFileSync(file, stripTypeScriptTypes(resolved));
  return import(pathToFileURL(file).href);
}

test("PD-431: official HWP shortcuts bind Alt+Shift+Enter and Ctrl+N,P / Ctrl+M,P chord", async () => {
  const { applyOfficialShortcuts, OFFICIAL_SHORTCUT_LABELS, createOfficialChordMatcher } = await loadTs(
    "apps/hwp-studio/src/command/official-shortcuts.ts",
  );
  assert.equal(OFFICIAL_SHORTCUT_LABELS["page:page-number"], "Ctrl+N,P");
  assert.equal(OFFICIAL_SHORTCUT_LABELS["page:section-break"], "Alt+Shift+Enter");

  const shortcuts = [];
  const registered = new Map([
    ["page:page-number", { id: "page:page-number", label: "쪽 번호 매기기…" }],
    ["page:section-break", { id: "page:section-break", label: "구역 나누기" }],
  ]);
  const registry = {
    get: (id) => registered.get(id),
    register: (cmd) => registered.set(cmd.id, cmd),
  };
  applyOfficialShortcuts(shortcuts, registry);
  assert.ok(
    shortcuts.some(([def, id]) => id === "page:section-break" && def.key === "enter" && def.alt && def.shift),
    "Alt+Shift+Enter added for page:section-break",
  );
  assert.equal(registered.get("page:page-number").shortcutLabel, "Ctrl+N,P");
  assert.equal(registered.get("page:section-break").shortcutLabel, "Alt+Shift+Enter");

  let clock = 1000;
  const matcher = createOfficialChordMatcher(() => clock);
  assert.equal(matcher.feed({ key: "n", code: "KeyN", ctrlKey: true, metaKey: false, altKey: false, shiftKey: false }), "arm");
  clock += 200;
  assert.equal(matcher.feed({ key: "p", code: "KeyP", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false }), "page:page-number");

  // Browser-safe Ctrl+M,P + Korean IME physical key codes
  assert.equal(matcher.feed({ key: "ㅡ", code: "KeyM", ctrlKey: true, metaKey: false, altKey: false, shiftKey: false }), "arm");
  clock += 100;
  assert.equal(matcher.feed({ key: "ㅔ", code: "KeyP", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false }), "page:page-number");

  // Expired chord returns null
  assert.equal(matcher.feed({ key: "m", code: "KeyM", ctrlKey: true, metaKey: false, altKey: false, shiftKey: false }), "arm");
  clock += 2000;
  assert.equal(matcher.feed({ key: "p", code: "KeyP", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false }), null);
});

test("PD-431: HWP security commands file:clear-password and file:convert-editable work cleanly", async () => {
  const { createSavePassword, CLEAR_DOCUMENT_PASSWORD_COMMAND_ID } = await loadTs("apps/hwp-studio/src/embed/save-password.ts");
  const { convertEditableCommand, CONVERT_EDITABLE_COMMAND_ID } = await loadTs("apps/hwp-studio/src/command/convert-editable.ts");
  assert.equal(CLEAR_DOCUMENT_PASSWORD_COMMAND_ID, "file:clear-password");
  assert.equal(CONVERT_EDITABLE_COMMAND_ID, "file:convert-editable");

  let clearedCount = 0;
  const wasm = { fileName: "sample.hwp", documentGeneration: 1, requiresPasswordForSave: false };
  const dirtyReasons = [];
  const services = {
    wasm,
    documentState: { markDirty: (r) => dirtyReasons.push(r) },
    setEditMode: (m) => { services.mode = m; },
    refreshDocumentStatus: () => { services.refreshed = true; },
  };
  const sp = createSavePassword(async () => "secret-123", () => {}, () => { clearedCount += 1; }, () => wasm.requiresPasswordForSave);
  assert.equal(sp.clearCommand.canExecute({ hasDocument: true }), false, "disabled before any password is set");

  await sp.command.execute(services);
  assert.equal(sp.isSet(wasm), true);
  assert.equal(sp.clearCommand.canExecute({ hasDocument: true }), true);

  sp.clearCommand.execute(services);
  assert.equal(sp.isSet(wasm), false);
  assert.equal(clearedCount, 1);
  assert.equal(sp.clearCommand.canExecute({ hasDocument: true }), false);

  // Also clears opened-with-password state
  wasm.requiresPasswordForSave = true;
  assert.equal(sp.clearCommand.canExecute({ hasDocument: true }), true);
  sp.clearCommand.execute(services);
  assert.equal(wasm.requiresPasswordForSave, false);
  assert.equal(clearedCount, 2);

  // convertToEditable command
  let converted = 0;
  wasm.doc = { convertToEditable: () => { converted += 1; } };
  convertEditableCommand.execute(services);
  assert.equal(converted, 1);
  assert.equal(services.mode, "normal");
  assert.equal(services.refreshed, true);
  assert.ok(dirtyReasons.includes("convert-editable"));
});

test("PD-431: HWP web fallback menu opens 글자 모양, 문단 모양, and splits tables cleanly", async () => {
  const h = await createRunHarness();
  const doc = h.document;
  doc.defaultView.__EASYOFFICE_ACTIVATE_MODULE__("HWP");
  await flushAsyncTurns(10);

  // Insert 3-row table directly in doc-editor
  const tbl = doc.createElement("table");
  tbl.className = "doc-inline-table";
  const tbody = doc.createElement("tbody");
  for (let r = 0; r < 3; r += 1) {
    const tr = doc.createElement("tr");
    const td = doc.createElement("td");
    td.appendChild(doc.createTextNode(`R${r + 1}`));
    tr.appendChild(td);
    tbody.appendChild(tr);
  }
  tbl.appendChild(tbody);
  h.editor.replaceChildren(tbl);

  // Verify 글자 모양… opens #doc-font-dialog with HWP title
  const charItem = doc.querySelector('.md-item[data-hwp-web-cmd="hwp-char-shape"]');
  assert.ok(charItem && !charItem.hidden, "글자 모양… visible in HWP web menu");
  h.userClick(charItem);
  await flushAsyncTurns(6);
  assert.equal(doc.getElementById("doc-font-dialog").open, true);
  assert.equal(doc.getElementById("doc-font-dialog-title").textContent, "글자 모양");
  doc.getElementById("doc-font-dialog").close();

  // Verify 문단 모양… opens #doc-paragraph-dialog with HWP title
  const paraItem = doc.querySelector('.md-item[data-hwp-web-cmd="hwp-para-shape"]');
  assert.ok(paraItem && !paraItem.hidden, "문단 모양… visible in HWP web menu");
  h.userClick(paraItem);
  await flushAsyncTurns(6);
  assert.equal(doc.getElementById("doc-paragraph-dialog").open, true);
  assert.equal(doc.getElementById("doc-paragraph-dialog-title").textContent, "문단 모양");
  doc.getElementById("doc-paragraph-dialog").close();

  // Verify 표 나누기 splits at row 1 (second row) into two sibling tables
  const row2Cell = tbody.children[1].children[0];
  h.selection.addRange(rangeOf(row2Cell.firstChild, 0, row2Cell.firstChild, 0));
  const splitItem = doc.querySelector('.md-item[data-hwp-web-cmd="hwp-table-split"]');
  assert.ok(splitItem && !splitItem.hidden, "표 나누기 visible in HWP web menu");
  h.userClick(splitItem);
  await flushAsyncTurns(6);
  const tables = h.editor.querySelectorAll("table");
  assert.equal(tables.length, 2, "table split into 2 tables");
  assert.equal(tables[0].querySelectorAll("tr").length, 1, "top table keeps row 1");
  assert.equal(tables[1].querySelectorAll("tr").length, 2, "bottom table gets rows 2-3");
});
