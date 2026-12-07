import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";
import { createRunHarness, p } from "./test-support/doc-run-harness.mjs";

// 접근성 검사 남은 규칙 (PD-463, PD-472): 도형·차트·문서 그림 대체 텍스트 대화상자·빠른 수정,
// 문서 콘텐츠 컨트롤 제목, 슬라이드 구역 이름·고유성, 시트 음수 빨간색 전용 서식·빈 시트.

const byId = (h, id) => h.document.getElementById(id);
const menuItem = (h) => h.document.querySelector('.md-item[data-verify-act="a11y-check"]');
const rows = (h) => Array.from(h.document.querySelectorAll("#a11y-check-list .a11y-check-row"));
const rowTexts = (h) => rows(h).map((r) => r.textContent);
const core = (h) => h.host.__EASYOFFICE_A11Y_CORE__;

const appendAll = (node) => {
  node.append = (...kids) => kids.forEach((k) => node.appendChild(k));
  return node;
};

async function runDoc(content) {
  const h = await createRunHarness(content);
  appendAll(h.editor);
  return h;
}

async function openCheck(h) {
  h.userClick(menuItem(h));
  await flushAsyncTurns(6);
}

function el(h, tag, attrs = {}, text = "") {
  const node = h.document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
  if (text) node.textContent = text;
  return appendAll(node);
}

test("core helpers: section names, control titles and red-only negative number formats", async () => {
  const c = core(await runDoc([p("본문")]));
  assert.equal(c.isDefaultSectionName(""), true);
  assert.equal(c.isDefaultSectionName("기본 구역"), true);
  assert.equal(c.isDefaultSectionName("제목 없는 구역"), true);
  assert.equal(c.isDefaultSectionName("Default Section"), true);
  assert.equal(c.isDefaultSectionName("Section 2"), true);
  assert.equal(c.isDefaultSectionName("1분기 실적"), false);

  assert.equal(c.isMissingControlTitle(""), true);
  assert.equal(c.isMissingControlTitle("Check1"), true);
  assert.equal(c.isMissingControlTitle("Dropdown2"), true);
  assert.equal(c.isMissingControlTitle("Text1"), true);
  assert.equal(c.isMissingControlTitle("동의 여부"), false);

  assert.equal(c.isNegativeRedOnlyFormat("#,##0;[Red]#,##0"), true);
  assert.equal(c.isNegativeRedOnlyFormat("#,##0;[빨강]#,##0"), true);
  assert.equal(c.isNegativeRedOnlyFormat("#,##0;[Color 3]#,##0"), true);
  assert.equal(c.isNegativeRedOnlyFormat("#,##0;[Red][$-412]#,##0"), true, "locale tag hyphen does not count as minus sign");
  assert.equal(c.isNegativeRedOnlyFormat("#,##0_);[Red]#,##0_)"), true, "padding _) does not count as visible parentheses");
  assert.equal(c.isNegativeRedOnlyFormat("[Red][<0]#,##0"), true, "conditional [<0] section 0 red-only is detected");
  assert.equal(c.isNegativeRedOnlyFormat("[>=0]#,##0;[<0][Red]#,##0"), true, "explicit [<0] negative section is detected");
  assert.equal(c.isNegativeRedOnlyFormat("[>=100]#,##0;[>0][Red]#,##0"), false, "positive [>0] 2nd section is not misclassified as negative");
  assert.equal(c.isNegativeRedOnlyFormat("[<0]#,##0;[Red]#,##0"), false, "2nd section is non-negative when section 0 owns [<0]");
  assert.equal(c.isNegativeRedOnlyFormat("[<0][Red]-#,##0"), false, "conditional [<0] with minus sign is safe");
  assert.equal(c.isNegativeRedOnlyFormat("#,##0;[Red]-#,##0"), false);
  assert.equal(c.isNegativeRedOnlyFormat("#,##0_);[Red](#,##0)"), false);
  assert.equal(c.isNegativeRedOnlyFormat('#,##0;[Red]"-"#,##0'), false);
  assert.equal(c.isNegativeRedOnlyFormat("#,##0;[Blue]#,##0"), false);
  assert.equal(c.isNegativeRedOnlyFormat("#,##0"), false);
  assert.equal(c.isNegativeRedOnlyFormat('"#;#[Red]0"0'), false, "semicolon inside quotes is not a section break");
  assert.equal(c.isNegativeRedOnlyFormat("0;" + "x".repeat(1000) + "[Red]0"), false, "hostile format scan is bounded");

  // Multi-byte UTF-8 alt text clipping matches Rust's 1,024-byte cap without splitting code points.
  const longKo = "가".repeat(400); // 1,200 UTF-8 bytes
  const clipped = c.cleanAltText("  " + longKo + "\u0007  ");
  assert.equal(clipped.length, 341, "341 * 3 = 1023 <= 1024 UTF-8 bytes");
  assert.ok(new TextEncoder().encode(clipped).length <= 1024);
  assert.equal(c.cleanAltText("a\u0000b\tc"), "abc");
});

test("document: picture alt dialog quick fix, shape/chart alt text and content control title", async () => {
  const h = await runDoc([p("본문")]);
  const img = el(h, "img", { alt: "", "data-eo-image-width-emu": "1440000", "data-eo-image-height-emu": "1440000" });
  const shape = el(h, "figure", { class: "eo-doc-shape", "data-eo-shape-kind": "rect" });
  const chart = el(h, "figure", { class: "eo-doc-chart", "data-eo-chart-kind": "column" });
  const ctrlNoTitle = el(h, "span", { class: "eo-form-ctrl", "data-eo-form": "checkbox", "data-eo-form-name": "Check1" }, "☐");
  const ctrlTitled = el(h, "span", { class: "eo-form-ctrl", "data-eo-form": "checkbox", "data-eo-form-name": "개인정보 동의" }, "☑");
  h.editor.append(img, shape, chart, ctrlNoTitle, ctrlTitled);

  await openCheck(h);
  const names = core(h).RULES;
  const texts = rowTexts(h);
  assert.equal(texts.filter((t) => t.includes(names.altText.name)).length, 3, "picture, shape and chart all report missing alt");
  assert.equal(texts.filter((t) => t.includes(names.contentControlTitle.name)).length, 1, "only untitled/default form control");

  // Quick fix on picture opens #doc-image-size-dialog and saves #doc-image-alt.
  const imgRow = rows(h).find((r) => r.textContent.includes("그림 1"));
  h.userClick(imgRow);
  const fixBtn = byId(h, "btn-a11y-check-fix");
  assert.equal(fixBtn.hidden, false);
  assert.equal(fixBtn.textContent, "대체 텍스트 추가");
  h.userClick(fixBtn);
  await flushAsyncTurns(4);
  const dlg = byId(h, "doc-image-size-dialog");
  assert.equal(dlg.open, true);
  byId(h, "doc-image-alt").value = "분기 매출 추이 그림";
  h.userClick(byId(h, "btn-doc-image-size-ok"));
  await flushAsyncTurns(4);
  assert.equal(img.getAttribute("alt"), "분기 매출 추이 그림");
  assert.equal(img.dataset.eoImageAlt, "분기 매출 추이 그림");

  // Quick fix on content control opens #doc-form-dialog with 제목 추가.
  h.host.__EASYOFFICE_A11Y_CHECK__.recheck();
  const ctrlRow = rows(h).find((r) => r.textContent.includes("콘텐츠 컨트롤 1"));
  h.userClick(ctrlRow);
  assert.equal(fixBtn.hidden, false);
  assert.equal(fixBtn.textContent, "제목 추가");
  h.userClick(fixBtn);
  await flushAsyncTurns(4);
  assert.equal(byId(h, "doc-form-dialog").open, true);
});

test("slide: shape/chart alt text and section name / uniqueness rules with rename quick fix", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-pd472-slide" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);
  const deck = h.host.__EASYOFFICE_OFFICE_PRINT__.slideDeckState;
  const base = { x: 20, y: 20, w: 120, h: 80 };
  deck.splice(0, deck.length,
    {
      title: "개요",
      section: { name: "기본 구역" },
      elements: [
        { id: "sh-1", kind: "shape", ...base, text: "상자", alt: "" },
        { id: "ch-1", kind: "chart", ...base, y: 120, title: "매출", alt: "chart.png" },
      ],
    },
    {
      title: "세부",
      section: { name: "실적" },
      elements: [{ id: "sh-2", kind: "shape", ...base, text: "설명됨", alt: "핵심 프로세스 도형" }],
    },
    {
      title: "요약",
      section: { name: "실적" },
      elements: [],
    },
  );
  await openCheck(h);
  const names = core(h).RULES;
  const texts = rowTexts(h);
  assert.ok(texts.some((t) => t.includes(names.altText.name) && t.includes("슬라이드 1 도형")));
  assert.ok(texts.some((t) => t.includes(names.altText.name) && t.includes("슬라이드 1 차트")));
  assert.equal(texts.filter((t) => t.includes(names.altText.name)).length, 2, "described shape on slide 2 is excluded");
  assert.equal(texts.filter((t) => t.includes(names.sectionName.name)).length, 1, "기본 구역 flagged");
  assert.equal(texts.filter((t) => t.includes(names.uniqueSection.name)).length, 2, "duplicate 구역 실적 flagged on both starts");

  const secRow = rows(h).find((r) => r.textContent.includes(names.sectionName.name));
  h.userClick(secRow);
  const fixBtn = byId(h, "btn-a11y-check-fix");
  assert.equal(fixBtn.hidden, false);
  assert.equal(fixBtn.textContent, "구역 이름 바꾸기");
});

test("sheet: shape/chart alt text, negative red-only format and empty sheet rules", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SHEET&win=w-pd472-sheet" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SHEET");
  await flushAsyncTurns(6);
  const opened = [];
  const store = {
    실적: {
      A1: { value: -500, style: { numFmt: "#,##0;[Red]#,##0" } },
      A2: { value: 500, style: { numFmt: "#,##0;[Red]#,##0" } },
      A3: { value: -500, style: { numFmt: "#,##0;[Red]-#,##0" } },
      A4: { value: -500, style: { numFmt: "#,##0;[Red](#,##0)" } },
    },
    빈시트: {},
  };
  const layout = {
    imagesOf: () => [],
    shapesOf: (s) => (s === "실적" ? [{ id: "sh-1", text: "화살표", alt: "" }, { id: "sh-2", text: "설명됨", alt: "흐름 화살표" }] : []),
    chartsOf: (s) => (s === "실적" ? [{ id: "ch-1", title: "분기 차트", alt: "" }] : []),
    tablesOf: () => [],
    pivotsOf: () => [],
    get: () => null,
  };
  h.host.__EASYOFFICE_SHEET_LAYOUT__ = { ...h.host.__EASYOFFICE_SHEET_LAYOUT__, ...layout };
  const api = h.host.__EASYOFFICE_CREATE_SHEET_A11Y__(
    { sheetDataStore: store, getActiveSheetName: () => "실적", snapshotDomSheetCells: null, switchSheet: async () => {}, selectRange: () => {} },
    { openImageDialog: () => false, openShapeDialog: (id) => opened.push("shape:" + id), openChartDialog: (id) => opened.push("chart:" + id) },
  );
  const collector = core(h).createCollector();
  api.collect(collector);
  const report = core(h).buildReport(collector);
  assert.deepEqual(report.items.map((i) => i.rule), ["altText", "altText", "negativeRedOnly", "emptySheet"]);
  assert.equal(report.items.find((i) => i.rule === "negativeRedOnly").where, "실적 A1");
  assert.equal(report.items.find((i) => i.rule === "emptySheet").where, "빈시트 (빈 시트)");

  for (const item of report.items.filter((i) => i.rule === "altText")) {
    assert.equal(await api.fixOf(item).run(), true);
  }
  assert.deepEqual(opened, ["shape:sh-1", "chart:ch-1"]);

  // A sole empty sheet is NOT flagged as emptySheet (cannot delete the only sheet).
  const single = h.host.__EASYOFFICE_CREATE_SHEET_A11Y__(
    { sheetDataStore: { 요약: {} }, getActiveSheetName: () => "요약", snapshotDomSheetCells: null, switchSheet: async () => {}, selectRange: () => {} },
    {},
  );
  const singleCol = core(h).createCollector();
  single.collect(singleCol);
  assert.equal(singleCol.findings.length, 0);

  // When cell scan hits LIMITS.cells on an earlier sheet, a later non-empty sheet is NOT falsely flagged as emptySheet.
  const origLimits = core(h).LIMITS;
  const savedCore = h.host.__EASYOFFICE_A11Y_CORE__;
  h.host.__EASYOFFICE_A11Y_CORE__ = Object.freeze({ ...savedCore, LIMITS: Object.freeze({ ...origLimits, cells: 2 }) });
  try {
    const cappedApi = h.host.__EASYOFFICE_CREATE_SHEET_A11Y__(
      {
        sheetDataStore: {
          첫시트: { A1: { value: "1" }, A2: { value: "2" } },
          둘째시트: { A1: { value: "내용있음" } },
        },
        getActiveSheetName: () => "첫시트",
        snapshotDomSheetCells: null,
        switchSheet: async () => {},
        selectRange: () => {},
      },
      {},
    );
    const cappedCol = h.host.__EASYOFFICE_A11Y_CORE__.createCollector();
    cappedApi.collect(cappedCol);
    assert.equal(cappedCol.findings.some((f) => f.rule === "emptySheet"), false, "budget-capped non-empty sheet must not report emptySheet");
  } finally {
    h.host.__EASYOFFICE_A11Y_CORE__ = savedCore;
  }
});
