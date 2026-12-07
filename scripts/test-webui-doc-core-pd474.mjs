import test from "node:test";
import assert from "node:assert/strict";
import { flushAsyncTurns } from "./webui-dom-harness.mjs";
import { createRunHarness, rangeOf, p } from "./test-support/doc-run-harness.mjs";

const byId = (h, id) => h.document.getElementById(id);
const click = (h, id) => byId(h, id).dispatchEvent({ type: "click" });

async function caretIn(h, node, offset = 0) {
  const target = node.firstChild || node;
  h.selection.addRange(rangeOf(target, offset, target, offset));
  h.document.dispatchEvent({ type: "selectionchange" });
  await flushAsyncTurns(6);
}

// ---- F1: Equation gallery, field font, Ink Equation

test("F1: all 6 equation gallery presets insert valid OMML, and ink stroke recognizer + LaTeX insert works", async () => {
  const h = await createRunHarness([p("수식 테스트")]);
  await caretIn(h, h.editor.firstChild, 2);
  const env = { module: "DOC", editor: h.editor, document: h.document, runs: h.host.__EASYOFFICE_DOC_RUNS_UI__ };
  const api = h.host.__EASYOFFICE_DOC_MATH_EDIT__;
  const convert = h.host.__EASYOFFICE_DOC_MATH_CONVERT__;

  // Every built-in preset must convert cleanly to OMML and insert
  for (const id of Object.keys(api.EQUATION_PRESETS)) {
    const made = convert.mathmlToOmml(api.EQUATION_PRESETS[id].mathml);
    assert.ok(made && made.omml.startsWith("<m:oMath"), `preset ${id} produces valid OMML`);
  }
  assert.equal(api.insertPreset(env, "quadratic"), true);
  assert.equal(h.editor.querySelectorAll(".eo-math").length, 1);
  assert.match(h.editor.querySelector(".eo-math").dataset.eoOmml, /<m:rad>/);
  assert.equal(api.insertPreset(env, "nonexistent"), false);

  // Offline ink stroke recognizer: horizontal bar with numerator & denominator strokes -> \frac{a}{b}
  const fracStrokes = [
    [[100, 30], [115, 45]],
    [[60, 80], [200, 82]],
    [[100, 120], [120, 140]],
  ];
  assert.equal(api.recognizeInkStrokes(fracStrokes), "\\frac{a}{b}");
  assert.equal(api.recognizeInkStrokes([]), "");

  // Ink dialog opens and inserts recognized/edited LaTeX as OMML
  assert.equal(api.openInkDialog(env), true);
  assert.equal(byId(h, "doc-math-ink-dialog").open, true);
  byId(h, "doc-math-ink-latex").value = "\\frac{x^2}{2}";
  click(h, "btn-doc-ink-ok");
  await flushAsyncTurns(6);
  assert.equal(byId(h, "doc-math-ink-dialog").open, false);
  const spans = h.editor.querySelectorAll(".eo-math");
  assert.equal(spans.length, 2);
  assert.match(spans[1].dataset.eoOmml, /<m:f><m:num>.*<m:sSup>/);
});

// ---- F2: Per-section page setup & page border `이 구역`

test("F2: per-section page setup and page border 이 구역 store sectionSetups, render per-page overlays, and round-trip in save payload", async () => {
  const h = await createRunHarness([
    p("1구역 본문"),
    p("2구역 본문"),
  ]);
  h.editor.children[0].dataset.eoSectionBreak = "nextPage";
  const meta = h.host.__EASYOFFICE_SAVE_DOC_META__;
  assert.equal(meta.sectionCountOf(h.editor), 2);
  await caretIn(h, h.editor.children[1], 0);
  assert.equal(meta.sectionIndexOfCaret(h.editor), 1);

  // Apply section-1 specific page border (`이 구역`) while section 0 has no border
  const env = { module: "DOC", editor: h.editor, document: h.document, runs: h.host.__EASYOFFICE_DOC_RUNS_UI__ };
  const border1 = {
    top: { style: "single", eighths: 12, color: "C00000", space: 12 },
    bottom: { style: "single", eighths: 12, color: "C00000", space: 12 },
    fromText: false,
    effect: "none",
  };
  h.host.__EASYOFFICE_DOC_PAGE_LOOK__.applyBorder(env, border1, "section", 1);
  const payload = meta.collectDocAnnotations(h.editor);
  assert.equal(payload.sectionSetups.length, 2);
  assert.equal(payload.sectionSetups[0].pageBorder, null);
  assert.equal(payload.sectionSetups[1].pageBorder.top.eighths, 12);
  assert.equal(payload.sectionSetups[1].pageBorder.top.color, "C00000");

  // Overlay renderer draws border ONLY on page 1 (section 1), not page 0 (section 0)
  const layer = h.document.createElement("div");
  const sheet0 = h.document.createElement("div");
  const sheet1 = h.document.createElement("div");
  layer.appendChild(sheet0);
  layer.appendChild(sheet1);
  const plan = {
    pageCount: 2,
    geo: { pitch: 1000, contentTop: 96, contentHeight: 800, padTop: 96, padRight: 96, padBottom: 96, padLeft: 96 },
    units: [
      { el: h.editor.children[0], page: 0, endPage: 0, top: 96, height: 24, lh: 24 },
      { el: h.editor.children[1], page: 1, endPage: 1, top: 1096, height: 24, lh: 24 },
    ],
  };
  h.host.__EASYOFFICE_DOC_PAGE_OVERLAYS__.renderSheetOverlays(h.editor, layer, plan);
  assert.equal(sheet0.querySelector(".eo-page-border"), null, "section 0 page has no border");
  assert.ok(sheet1.querySelector(".eo-page-border"), "section 1 page draws its section border");

  // Reopen metadata preserves sectionSetups
  const packed = meta.wordMetaOfOpen({ sectionSetups: payload.sectionSetups }, "sec.docx");
  const back = meta.wordMetaPayload(packed);
  assert.equal(back.sectionSetups.length, 2);
  assert.equal(back.sectionSetups[1].pageBorder.top.eighths, 12);
});

// ---- F4: DOC native chart DOM <-> save payload round-trip

test("F4: DOC chart block round-trips through file-open chartSpec and save-payload walkDocChart", async () => {
  const h = await createRunHarness([p("본문")]);
  const model = h.host.__EASYOFFICE_DOC_WORD_MODEL__;
  const open = h.host.__EASYOFFICE_FILE_OPEN_UTILS__;
  const chartBlock = {
    type: "chart",
    chartType: "line",
    title: "월별 추이",
    legend: "bottom",
    categories: ["1월", "2월", "3월"],
    series: [
      { name: "계획", values: [10, 20, 30] },
      { name: "실적", values: [12, 18, 35] },
    ],
    alt: "월별 추이 선형 차트",
  };
  const nodes = open.buildEditorNodes([chartBlock]);
  assert.equal(nodes.length, 1);
  assert.equal(nodes[0].tag, "figure");
  assert.equal(nodes[0].data.eoChart, "line");
  assert.equal(nodes[0].data.eoChartTitle, "월별 추이");

  // Materialize figure in editor and verify save-payload emits native { type: "chart", ... }
  const fig = h.document.createElement("figure");
  fig.className = "eo-doc-chart";
  Object.assign(fig.dataset, nodes[0].data);
  h.editor.appendChild(fig);
  const blocks = h.host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(h.editor);
  const saved = blocks.find((b) => b.type === "chart");
  assert.ok(saved, "native chart block emitted");
  assert.equal(saved.chartType, "line");
  assert.equal(saved.title, "월별 추이");
  assert.equal(saved.legend, "bottom");
  assert.deepEqual(saved.categories, ["1월", "2월", "3월"]);
  assert.deepEqual(saved.series, chartBlock.series);
  assert.equal(saved.alt, "월별 추이 선형 차트");
  assert.ok(model.chartSpec);
});

// ---- F5: Mail merge `.xlsx` multi-sheet direct connection + Fail-Closed bounds

test("F5: mail merge parses multi-sheet xlsx workbooks, switches sheets, and fails closed on overflow/corrupt inputs", async () => {
  const h = await createRunHarness([p("안녕하세요 {{이름}} ({{부서}})님")]);
  const mmData = h.host.__EASYOFFICE_DOC_MAILMERGE_DATA__;
  const sheets = [
    {
      name: "고객목록",
      cells: [
        { ref: "A1", raw: "이름" },
        { ref: "B1", raw: "부서" },
        { ref: "A2", raw: "김민수" },
        { ref: "B2", raw: "영업팀" },
        { ref: "A3", raw: "이서연" },
        { ref: "B3", raw: "개발팀" },
      ],
    },
    {
      name: "VIP",
      cells: [
        { ref: "A1", raw: "이름" },
        { ref: "B1", raw: "부서" },
        { ref: "A2", raw: "박지훈" },
        { ref: "B2", raw: "임원실" },
      ],
    },
  ];
  const s1 = mmData.parseWorkbookSheets(sheets);
  assert.equal(s1.activeSheet, "고객목록");
  assert.deepEqual(s1.sheetNames, ["고객목록", "VIP"]);
  assert.deepEqual(s1.fields, ["이름", "부서"]);
  assert.equal(s1.records.length, 2);
  assert.equal(s1.records[0]["이름"], "김민수");

  const s2 = mmData.parseWorkbookSheets(sheets, "VIP");
  assert.equal(s2.activeSheet, "VIP");
  assert.equal(s2.records.length, 1);
  assert.equal(s2.records[0]["부서"], "임원실");

  // Fail-closed: >500 rows, header-only, missing sheet, empty/oversized bytes, decoder error
  const hugeCells = [{ ref: "A1", raw: "이름" }];
  for (let r = 2; r <= 502; r += 1) hugeCells.push({ ref: "A" + r, raw: "사용자" + r });
  const overflow = mmData.parseWorkbookSheets([{ name: "Big", cells: hugeCells }]);
  assert.match(overflow.error, /500건/);

  assert.match(mmData.parseWorkbookSheets([{ name: "Empty", cells: [{ ref: "A1", raw: "이름" }] }]).error, /머리글/);
  assert.match(mmData.parseWorkbookSheets(sheets, "없는시트").error, /찾을 수 없습니다/);

  const emptyRes = await mmData.decodeXlsxForMailMerge(new Uint8Array(0), "a.xlsx", async () => ({}), () => "", () => "");
  assert.match(emptyRes.error, /비어 있습니다/);
  const bigRes = await mmData.decodeXlsxForMailMerge(new Uint8Array(mmData.MAX_SOURCE_BYTES + 1), "a.xlsx", async () => ({}), () => "", () => "");
  assert.match(bigRes.error, /2 MiB/);
  const errRes = await mmData.decodeXlsxForMailMerge(new Uint8Array([1, 2, 3]), "bad.xlsx", async () => ({ status: "ERROR", error: "암호화된 파일" }), () => "AQID", () => "");
  assert.equal(errRes.error, "암호화된 파일");

  // Happy path IPC decode -> sheet select UI populates & switches cleanly
  h.host.__EASYOFFICE_INVOKE_BACKEND__ = async (cmd, rawReq) => {
    assert.equal(cmd, "convert_document_format");
    const req = JSON.parse(rawReq);
    assert.equal(req.action, "decode");
    assert.equal(req.maxRows, mmData.MAX_RECORDS + 2);
    return { status: "OK", module: "SHEET", sheets };
  };
  const ext = h.host.__EASYOFFICE_CREATE_DOC_DIALOGS_EXT__({
    document: h.document,
    closeDialog: () => {},
    openToolDialog: () => {},
    withDocStyleUndo: (fn) => fn(),
    computeSmartStats: () => {},
    renderModuleOutline: () => {},
    getActiveModule: () => "DOC",
    getDocRuns: () => h.host.__EASYOFFICE_DOC_RUNS_UI__,
    setFeedback: () => {},
  });
  const ok = await ext.loadMergeXlsxBytes(new Uint8Array([80, 75, 3, 4]), "list.xlsx");
  assert.equal(ok, true);
  assert.equal(byId(h, "doc-mailmerge-sheet-row").hidden, false);
  assert.equal(byId(h, "doc-mailmerge-sheet").value, "고객목록");
  assert.match(byId(h, "doc-mailmerge-status").textContent, /레코드 2건/);

  // Multi-sheet workbook where Sheet 1 is empty/cover and Sheet 2 holds recipients must auto-select Sheet 2 and keep selector open
  const coverPlusData = [
    { name: "표지", cells: [{ ref: "A1", raw: "안내" }] },
    {
      name: "수신자",
      cells: [
        { ref: "A1", display: "", raw: "이름" },
        { ref: "B1", raw: "부서" },
        { ref: "A2", display: "", raw: "정하늘" },
        { ref: "B2", raw: "기획팀" },
      ],
    },
  ];
  assert.equal(ext.loadMergeWorkbookSheets(coverPlusData, ""), true);
  assert.equal(byId(h, "doc-mailmerge-sheet-row").hidden, false);
  assert.equal(byId(h, "doc-mailmerge-sheet").value, "수신자");
  assert.match(byId(h, "doc-mailmerge-status").textContent, /수신자/);
  // Switching back to empty sheet fails cleanly WITHOUT hiding the sheet selector
  assert.equal(ext.loadMergeWorkbookSheets(coverPlusData, "표지"), false);
  assert.equal(byId(h, "doc-mailmerge-sheet-row").hidden, false);
});

test("PD-474 regressions: multi-exponent ink LaTeX, section-0 이 구역 isolation, and chart comma/colon/left-legend round-trip", async () => {
  const h = await createRunHarness([p("1구역 본문"), p("2구역 본문")]);
  h.editor.children[0].dataset.eoSectionBreak = "nextPage";
  const env = { module: "DOC", editor: h.editor, document: h.document, runs: h.host.__EASYOFFICE_DOC_RUNS_UI__ };
  const mathApi = h.host.__EASYOFFICE_DOC_MATH_EDIT__;
  const convert = h.host.__EASYOFFICE_DOC_MATH_CONVERT__;

  // 1. Ink LaTeX parser must handle multiple exponents cleanly (including 3-stroke default "x^2 + y^2") and fail closed on deep nesting
  for (const expr of ["x^2 + y^2", "a^2 + b^2 = c^2", "a + b^2", "\\sqrt[3]{x} + \\alpha"]) {
    const mml = mathApi.simpleLatexToMathMl(expr);
    assert.ok(mml, `valid MathML for ${expr}`);
    const omml = convert.mathmlToOmml(mml);
    assert.ok(omml && omml.omml.startsWith("<m:oMath"), `valid OMML for ${expr}`);
  }
  assert.match(mathApi.simpleLatexToMathMl("x^2 + y^2"), /<msup><mi>x<\/mi><mn>2<\/mn><\/msup><mo>\+<\/mo><msup><mi>y<\/mi><mn>2<\/mn><\/msup>/);
  assert.equal(mathApi.simpleLatexToMathMl("{".repeat(30) + "x" + "}".repeat(30)), null, "deep nesting fails closed");

  // 2. Applying section-0 이 구역 page border must NOT bleed onto section 1
  const border0 = {
    top: { style: "single", eighths: 8, color: "1F4E79", space: 12 },
    bottom: { style: "single", eighths: 8, color: "1F4E79", space: 12 },
    fromText: false,
    effect: "none",
  };
  h.host.__EASYOFFICE_DOC_PAGE_LOOK__.applyBorder(env, border0, "section", 0);
  const meta = h.host.__EASYOFFICE_SAVE_DOC_META__;
  const payload = meta.collectDocAnnotations(h.editor);
  assert.equal(payload.sectionSetups.length, 2);
  assert.equal(payload.sectionSetups[0].pageBorder.top.eighths, 8);
  assert.equal(payload.sectionSetups[1].pageBorder, null, "section 1 must keep explicit null border");

  // 3. Chart with legend="left", commas in categories, and colons in series names round-trips losslessly
  const specialChart = {
    type: "chart",
    chartType: "column",
    title: "지역별 실적",
    legend: "left",
    categories: ["Q1, 2026", "Q2, 2026"],
    series: [{ name: "매출: 국내", values: [100, 150] }],
  };
  const nodes = h.host.__EASYOFFICE_FILE_OPEN_UTILS__.buildEditorNodes([specialChart]);
  const fig = h.document.createElement("figure");
  fig.className = "eo-doc-chart";
  Object.assign(fig.dataset, nodes[0].data);
  h.editor.appendChild(fig);
  const ext = h.host.__EASYOFFICE_CREATE_DOC_DIALOGS_EXT__({
    document: h.document,
    closeDialog: () => {},
    openToolDialog: () => {},
    withDocStyleUndo: (fn) => fn(),
    computeSmartStats: () => {},
    renderModuleOutline: () => {},
    getActiveModule: () => "DOC",
    getDocRuns: () => h.host.__EASYOFFICE_DOC_RUNS_UI__,
    setFeedback: () => {},
  });
  ext.hydrateDocCharts(h.editor);
  assert.equal(fig.dataset.eoChartLegend, "left");
  const saved = h.host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(h.editor).find((b) => b.type === "chart");
  assert.equal(saved.legend, "left");
  assert.deepEqual(saved.categories, ["Q1, 2026", "Q2, 2026"]);
  assert.deepEqual(saved.series, [{ name: "매출: 국내", values: [100, 150] }]);
});
