import assert from "node:assert/strict";

// 접근성 검사 (PD-463) in a real WebKit: the window is not modal, lists the findings with the official rule names, a click goes to
// the object and shows 추가 정보, and an edit of the document checks again (the MutationObserver and the debounce are real here).

const PIXEL = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
const RULE = {
  altText: "텍스트 형태가 아닌 모든 콘텐츠에 대체 텍스트가 있습니다.",
  tableHeader: "표에서 열 머리글 정보를 지정합니다.",
  contrast: "텍스트와 배경의 대비가 충분합니다.",
  slideTitle: "모든 슬라이드에 제목이 있습니다.",
  sheetName: "시트 탭에는 적절한 이름이 있습니다.",
};
const open = (page) => page.evaluate(() => document.querySelector('#menu-bar .md-item[data-verify-act="a11y-check"]').click());
const rows = (page) => page.evaluate(() => Array.from(document.querySelectorAll("#a11y-check-list .a11y-check-row")).map((r) => r.textContent));
const rowsWhere = (page, text) => rows(page).then((list) => list.filter((t) => t.includes(text)));
const waitRows = (page, rule, count) =>
  page.waitForFunction(([name, n]) => Array.from(document.querySelectorAll("#a11y-check-list .a11y-check-row")).filter((r) => r.textContent.includes(name)).length === n, [rule, count]);

export const docA11yPd463Steps = [
  ["접근성 검사 lists a picture without alternative text, a table without a header and faint text, stays open while editing and checks again (PD-463)", async (page) => {
    await page.evaluate((src) => {
      document.getElementById("doc-editor").innerHTML =
        `<p>본문</p><p><img id="a11y-pic" src="${src}" alt=""></p>`
        + `<table id="a11y-table"><tbody><tr><td>가</td><td>나</td></tr></tbody></table>`
        + `<p><span id="a11y-faint">흐린 글자</span></p>`;
      // The page's CSP refuses a style attribute in markup; the editor sets colors through the style object.
      document.getElementById("a11y-faint").style.color = "#cccccc";
    }, PIXEL);
    await open(page);
    await page.waitForSelector("#a11y-check-dialog[open]");
    assert.equal(await page.evaluate(() => document.getElementById("a11y-check-dialog").matches(":modal")), false, "the window is not modal");
    assert.equal((await rowsWhere(page, RULE.altText)).length, 1);
    assert.equal((await rowsWhere(page, RULE.tableHeader)).length, 1);
    assert.equal((await rowsWhere(page, RULE.contrast)).length, 1);
    await page.click("#a11y-check-list .a11y-check-row");
    const detail = await page.textContent("#a11y-check-detail");
    assert.ok(detail.includes("이 오류를 해결해야 하는 이유") && detail.includes("권장 작업"), detail);
    // The document is edited while the window is open: the check follows after the debounce.
    await page.evaluate(() => document.getElementById("a11y-pic").setAttribute("alt", "하얀 한 점"));
    await waitRows(page, RULE.altText, 0);
    // 머리글 행 반복 from the quick fix of the table.
    await page.evaluate(() => {
      const row = Array.from(document.querySelectorAll("#a11y-check-list .a11y-check-row")).find((r) => r.textContent.includes("표에서 열 머리글"));
      row.click();
    });
    assert.equal(await page.textContent("#btn-a11y-check-fix"), "머리글 행 반복");
    await page.click("#btn-a11y-check-fix");
    await waitRows(page, RULE.tableHeader, 0);
    await page.click("#a11y-check-dialog [data-dialog-close]");
    await page.waitForFunction(() => !document.getElementById("a11y-check-dialog").open);
  }],
];

export const slideA11yPd463Steps = [
  ["접근성 검사 lists the slide without a title and faint text, and the title typed on the slide clears the finding (PD-463)", async (page) => {
    await page.evaluate(() => {
      const canvas = window.__EASYOFFICE_SLIDE_CANVAS__;
      for (const id of canvas.getElements().map((e) => e.id)) canvas.deleteElement(id);
      canvas.addElement({ kind: "textbox", x: 80, y: 200, w: 300, h: 60, text: "흐린 글자", color: "CCCCCC", fontSizePt: 14 });
    });
    await open(page);
    await page.waitForSelector("#a11y-check-dialog[open]");
    assert.equal((await rowsWhere(page, RULE.contrast)).length, 1);
    const titled = (await rowsWhere(page, RULE.slideTitle)).length;
    await page.evaluate(() => {
      window.__EASYOFFICE_OFFICE_PRINT__.slideDeckState[0].title = "";
      document.getElementById("slide-title-zone").focus();
    });
    await page.keyboard.type("제목");
    await page.waitForFunction(() => window.__EASYOFFICE_OFFICE_PRINT__.slideDeckState[0].title !== "");
    await waitRows(page, RULE.slideTitle, Math.max(0, titled - 1));
    await page.click("#a11y-check-dialog [data-dialog-close]");
  }],
];

export const sheetA11yPd463Steps = [
  ["접근성 검사 names the sheet tab that still has its default name (PD-463)", async (page) => {
    await open(page);
    await page.waitForSelector("#a11y-check-dialog[open]");
    const named = await rowsWhere(page, RULE.sheetName);
    assert.equal(named.length, 1, `one default sheet name (${(await rows(page)).join(" | ")})`);
    assert.ok(named[0].includes("Sheet1"), named[0]);
    await page.click("#a11y-check-dialog [data-dialog-close]");
  }],
];
