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

test("PD-474 reviewer fixes: section binding single/0 override, toolbar turn/nextMargins sectionSetups sync, 10-kind chart edit, mailmerge strict limits/race/clear, and math clamp/edit-block", async () => {
  const h = await createRunHarness([p("1구역 본문"), p("2구역 본문")]);
  h.editor.children[0].dataset.eoSectionBreak = "nextPage";
  const meta = h.host.__EASYOFFICE_SAVE_DOC_META__;
  const psCore = h.host.__EASYOFFICE_DOC_PAGE_SETUP_CORE__;
  const psApi = h.host.__EASYOFFICE_CREATE_DOC_PAGE_SETUP__({
    document: h.document,
    activeMod: () => "DOC",
    withUndo: (fn) => fn(),
    setFeedback: () => {},
  });

  // 1. Section 0 has duplex binding + 10mm gutter; Section 1 explicitly clears binding to single/0.
  const baseWithGutter = {
    width: 11906, height: 16838,
    top: 1440, bottom: 1440, header: 720, footer: 720, left: 1440, right: 1440,
    binding: 1, gutter: 567,
  };
  psCore.applyToEditor(h.editor, baseWithGutter);
  await caretIn(h, h.editor.children[1], 0);
  assert.equal(psApi.open(), true);
  byId(h, "doc-ps-apply-to").value = "section";
  byId(h, "doc-ps-multi").value = "0";
  byId(h, "doc-ps-gutter-pos").value = "0";
  byId(h, "doc-ps-gutter").value = "0";
  assert.equal(psApi.apply(), true);
  const annAfterBinding = meta.collectDocAnnotations(h.editor);
  assert.equal(annAfterBinding.sectionSetups.length, 2);
  assert.equal(annAfterBinding.sectionSetups[0].binding.kind, "duplex");
  assert.equal(annAfterBinding.sectionSetups[0].binding.gutter, 567);
  assert.deepEqual(
    annAfterBinding.sectionSetups[1].binding,
    { kind: "single", gutter: 0 },
    "section 1 explicit single/0 binding must survive save payload",
  );
  const reopenedBinding = meta.wordMetaPayload(meta.wordMetaOfOpen({ sectionSetups: annAfterBinding.sectionSetups }, "b.docx"));
  assert.deepEqual(reopenedBinding.sectionSetups[1].binding, { kind: "single", gutter: 0 });

  // 2. Toolbar turn() & nextMargins() must sync sectionSetups[0] (and active section when caret is in section 1)
  await caretIn(h, h.editor.children[0], 0);
  assert.equal(psApi.turn(), true);
  const afterTurn0 = meta.collectDocAnnotations(h.editor);
  assert.equal(psCore.parse(h.editor.dataset.eoPage).width, 16838);
  assert.equal(afterTurn0.sectionSetups[0].paper.width, 16838, "sectionSetups[0] must match toolbar landscape turn");
  assert.equal(afterTurn0.sectionSetups[0].paper.height, 11906);
  assert.equal(afterTurn0.sectionSetups[1].paper.width, 11906, "section 1 stays portrait");

  const prevLeft0 = afterTurn0.sectionSetups[0].margins.left;
  assert.equal(psApi.nextMargins(), true);
  const afterMargins0 = meta.collectDocAnnotations(h.editor);
  assert.notEqual(afterMargins0.sectionSetups[0].margins.left, prevLeft0, "sectionSetups[0] margins must sync");
  assert.equal(afterMargins0.sectionSetups[0].margins.left, psCore.parse(h.editor.dataset.eoPage).left);

  await caretIn(h, h.editor.children[1], 0);
  assert.equal(psApi.turn(), true);
  const afterTurn1 = meta.collectDocAnnotations(h.editor);
  assert.equal(afterTurn1.sectionSetups[1].paper.width, 16838, "section 1 turns to landscape");
  assert.equal(afterTurn1.sectionSetups[0].paper.width, 16838, "section 0 remains unchanged");

  // 3. Non-4-kind chart edit (combo/bubble/stock/scatter/doughnut/radar) preserves chartType & comma/colon names
  const chartTypeSelect = byId(h, "doc-chart-type");
  const optValues = Array.from(chartTypeSelect.options || chartTypeSelect.children || []).map((o) => o.value);
  for (const k of ["column", "bar", "line", "pie", "scatter", "doughnut", "radar", "bubble", "stock", "combo"]) {
    assert.ok(optValues.includes(k), `#doc-chart-type must include ${k}`);
  }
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
  const comboBlock = {
    type: "chart",
    chartType: "combo",
    title: "복합 실적",
    legend: "left",
    categories: ["Q1, 2026", "Q2, 2026"],
    series: [
      { name: "매출: 국내", values: [100, 150] },
      { name: "목표: 연간", values: [120, 180] },
    ],
  };
  const comboNodes = h.host.__EASYOFFICE_FILE_OPEN_UTILS__.buildEditorNodes([comboBlock]);
  const comboFig = h.document.createElement("figure");
  comboFig.className = "eo-doc-chart";
  Object.assign(comboFig.dataset, comboNodes[0].data);
  h.editor.appendChild(comboFig);
  ext.openChartDialog(comboFig);
  assert.equal(byId(h, "doc-chart-type").value, "combo");
  byId(h, "doc-chart-title-input").value = "복합 실적 (수정)";
  click(h, "btn-doc-chart-ok");
  const savedCombo = h.host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(h.editor).find((b) => b.type === "chart");
  assert.equal(savedCombo.chartType, "combo", "non-4-kind chartType must not collapse to column");
  assert.equal(savedCombo.title, "복합 실적 (수정)");
  assert.deepEqual(savedCombo.categories, ["Q1, 2026", "Q2, 2026"]);
  assert.deepEqual(savedCombo.series, [
    { name: "매출: 국내", values: [100, 150] },
    { name: "목표: 연간", values: [120, 180] },
  ]);

  // 3b. Trailing comma or blank series values must NOT inject bogus 0 into series
  ext.openChartDialog(comboFig);
  byId(h, "doc-chart-series").value = "매출: 국내: 100, 150, \n빈계열: \n목표: 연간: 120, , 180";
  click(h, "btn-doc-chart-ok");
  const savedAfterTrail = h.host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(h.editor).find((b) => b.type === "chart");
  assert.deepEqual(savedAfterTrail.series, [
    { name: "매출: 국내", values: [100, 150] },
    { name: "목표: 연간", values: [120, 180] },
  ], "trailing commas and blank value lines must not fabricate 0 values");

  // 6. Mail merge .xlsx strict limit & truncation warning fail-closed + 65-col overflow fail-closed
  const mmData = h.host.__EASYOFFICE_DOC_MAILMERGE_DATA__;
  let capturedReq = null;
  const truncRes = await mmData.decodeXlsxForMailMerge(
    new Uint8Array([80, 75, 3, 4]),
    "big600.xlsx",
    async (_cmd, raw) => {
      capturedReq = JSON.parse(raw);
      return {
        status: "OK",
        module: "SHEET",
        warnings: ["편집기 격자(최대 502행 × 64열) 밖의 셀 98개는 가져오지 않았습니다."],
        sheets: [{ name: "Sheet1", cells: [{ ref: "A1", raw: "이름" }, { ref: "A2", raw: "김" }] }],
      };
    },
    () => "UEsDBA==",
    () => "",
  );
  assert.equal(capturedReq.strictGridLimits, true, "decodeXlsxForMailMerge must request strictGridLimits");
  assert.ok(truncRes.error, "grid truncation warning must fail closed");
  const col65 = mmData.parseWorkbookSheets([{
    name: "Wide",
    cells: [{ ref: "A1", raw: "이름" }, { ref: "A2", raw: "김" }, { ref: "BM1", raw: "초과열" }],
  }]);
  assert.ok(col65.error, "65th column (BM) must fail closed");

  // 7a. Switching to empty sheet clears previous mergeRecords & rows so stale records cannot merge
  const coverPlusData = [
    { name: "표지", cells: [{ ref: "A1", raw: "안내" }] },
    {
      name: "수신자",
      cells: [
        { ref: "A1", raw: "이름" },
        { ref: "A2", raw: "정하늘" },
        { ref: "A3", raw: "한지우" },
      ],
    },
  ];
  assert.equal(ext.loadMergeWorkbookSheets(coverPlusData, ""), true);
  assert.equal(byId(h, "doc-mailmerge-nav").hidden, false);
  assert.equal(byId(h, "btn-doc-mailmerge-all").hidden, false);
  assert.equal(ext.loadMergeWorkbookSheets(coverPlusData, "표지"), false);
  assert.equal(byId(h, "doc-mailmerge-nav").hidden, true, "nav must hide after empty sheet switch");
  assert.equal(byId(h, "btn-doc-mailmerge-all").hidden, true, "batch merge must hide after empty sheet switch");
  const clearedVals = Array.from(byId(h, "doc-mailmerge-rows").querySelectorAll(".doc-mm-val")).map((i) => i.value);
  assert.ok(clearedVals.every((v) => v === ""), "stale field values must be cleared");
  click(h, "btn-doc-mailmerge-all");
  assert.match(byId(h, "doc-mailmerge-status").textContent, /연결된 데이터 원본이 없습니다/);

  // 7b. Async .xlsx load race: late response after CSV switch must NOT overwrite CSV records
  let resolveLateXlsx;
  h.host.__EASYOFFICE_INVOKE_BACKEND__ = () => new Promise((r) => { resolveLateXlsx = r; });
  const pendingXlsx = ext.loadMergeXlsxBytes(new Uint8Array([80, 75, 3, 4]), "slow.xlsx");
  assert.equal(ext.loadMergeDataText("이름,부서\n최수빈,인사팀", "fast.csv"), true);
  resolveLateXlsx({
    status: "OK",
    module: "SHEET",
    sheets: [{ name: "늦은시트", cells: [{ ref: "A1", raw: "이름" }, { ref: "A2", raw: "덮어쓰기금지" }] }],
  });
  assert.equal(await pendingXlsx, false, "stale async xlsx load must be discarded");
  assert.equal(byId(h, "doc-mailmerge-sheet-row").hidden, true, "CSV load must keep sheet selector hidden");
  const csvVals = Array.from(byId(h, "doc-mailmerge-rows").querySelectorAll(".doc-mm-val")).map((i) => i.value);
  assert.ok(csvVals.includes("최수빈"), "CSV record must remain active");

  // 7c. Async .xlsx load race: late response after applyMailMergeDialog closes dialog must be discarded
  let resolveAfterApply;
  h.host.__EASYOFFICE_INVOKE_BACKEND__ = () => new Promise((r) => { resolveAfterApply = r; });
  ext.openMailMergeDialog(() => {});
  const pendingAfterApply = ext.loadMergeXlsxBytes(new Uint8Array([80, 75, 3, 4]), "slow2.xlsx");
  click(h, "btn-doc-mailmerge-apply");
  resolveAfterApply({
    status: "OK",
    module: "SHEET",
    sheets: [{ name: "적용후시트", cells: [{ ref: "A1", raw: "이름" }, { ref: "A2", raw: "닫힌뒤오염" }] }],
  });
  assert.equal(await pendingAfterApply, false, "late xlsx load after apply close must be discarded");

  // 8a. Math insert clamps stale text offset so shortened text node does NOT throw IndexSizeError
  const mathApi = h.host.__EASYOFFICE_DOC_MATH_EDIT__;
  const mathEnv = { module: "DOC", editor: h.editor, document: h.document, runs: h.host.__EASYOFFICE_DOC_RUNS_UI__ };
  await caretIn(h, h.editor.children[0], 5);
  assert.equal(mathApi.openInkDialog(mathEnv), true);
  h.editor.children[0].firstChild.nodeValue = "가";
  byId(h, "doc-math-ink-latex").value = "x^2";
  click(h, "btn-doc-ink-ok");
  await flushAsyncTurns(4);
  assert.equal(h.editor.querySelectorAll(".eo-math").length, 1, "clamped offset inserts without IndexSizeError");

  // 8b. Math commit re-checks edit restriction (guardEditing) at commit time
  await caretIn(h, h.editor.children[0], 0);
  assert.equal(mathApi.openInkDialog(mathEnv), true);
  const origReview = h.host.__EASYOFFICE_DOC_REVIEW_PANE__;
  h.host.__EASYOFFICE_DOC_REVIEW_PANE__ = { guardEditing: () => true };
  try {
    byId(h, "doc-math-ink-latex").value = "y^2";
    click(h, "btn-doc-ink-ok");
    await flushAsyncTurns(4);
    assert.equal(h.editor.querySelectorAll(".eo-math").length, 1, "edit restriction must block commit");
    assert.match(byId(h, "doc-math-ink-status").textContent, /편집이 제한/);
  } finally {
    h.host.__EASYOFFICE_DOC_REVIEW_PANE__ = origReview;
  }
});
