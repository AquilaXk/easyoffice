import assert from "node:assert/strict";

// The document steps of PD-457 in a real WebKit against the real engine: a citation and the bibliography through the forms with the
// real pointer and keyboard, the sources and the BIBLIOGRAPHY block saved to a DOCX and read back by the engine, the layout of the
// hanging entries after the layout is settled, and WordArt as a text box whose run carries the effects.

const EDITOR = "#doc-editor";
const menu = (page, cmd) => page.evaluate((name) => document.querySelector(`.md-item[data-studio-menu-cmd="${name}"]`).click(), cmd);
const settled = (page) => page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));

// The payload of the editor through the engine: the saved docx and what the engine reads back from it, as the open JSON text.
const throughEngine = (page) =>
  page.evaluate(async () => {
    const editor = document.getElementById("doc-editor");
    const blocks = window.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(editor);
    const notes = window.__EASYOFFICE_SAVE_DOC_META__.collectDocAnnotations(editor);
    const call = async (command, payload) => {
      const response = await fetch("/api/ipc", {
        method: "POST",
        headers: { "Content-Type": "application/json", "X-EasyOffice-Ipc": "1" },
        body: JSON.stringify({ command, payload: JSON.stringify(payload) }),
      });
      if (!response.ok) throw new Error("ipc " + response.status + " " + (await response.text()));
      return response.json();
    };
    const saved = await call("convert_document_format", { targetFormat: "docx", blocks, bibliography: notes.bibliography });
    const opened = await call("convert_document_format", { action: "decode", fileName: "x.docx", sourceBase64: saved.convertedBase64 });
    return { blocks, opened: JSON.stringify(opened) };
  });

async function fill(page, texts) {
  await page.evaluate((lines) => {
    document.getElementById("doc-editor").replaceChildren(
      ...lines.map((text) => {
        const p = document.createElement("p");
        p.textContent = text;
        return p;
      })
    );
  }, texts);
}

// A source made through the form with the pointer: the caret in the paragraph `index`, 인용 삽입, 새 원본 추가….
async function cite(page, index, { type, authors, values }) {
  await page.click(`${EDITOR} > p:nth-child(${index})`);
  await menu(page, "insert-citation");
  await page.waitForSelector("#doc-cite-dialog[open]");
  await page.click("#btn-doc-cite-new");
  await page.waitForSelector("#doc-source-dialog[open]");
  await page.selectOption("#doc-src-type", type);
  await page.fill("#doc-src-authors", authors);
  for (const [name, value] of Object.entries(values)) await page.fill(`#doc-src-f-${name}`, value);
  await page.click("#btn-doc-src-ok");
  await page.waitForFunction(() => !document.getElementById("doc-source-dialog").open);
}

// A document of three paragraphs with a citation of a book in the first and of an article in the second (each step starts on its own page).
async function twoCitations(page) {
  await fill(page, ["첫째 문단", "둘째 문단", "끝"]);
  await cite(page, 1, { type: "Book", authors: "Smith, John", values: { Title: "Deep Work", Year: "2020", Publisher: "Hanbit" } });
  await cite(page, 2, { type: "JournalArticle", authors: "김철수", values: { Title: "정렬에 관하여", JournalName: "질서 저널", Year: "2019", Volume: "12", Issue: "3", Pages: "45-67" } });
}

export const docPd457Steps = [
  ["인용 삽입 and 참고 문헌 삽입: the sources and the BIBLIOGRAPHY block survive the engine, and the entries hang", async (page) => {
    await twoCitations(page);
    assert.deepEqual(await page.$$eval(`${EDITOR} [data-eo-field-code^="CITATION"]`, (n) => n.map((f) => [f.dataset.eoFieldCode, f.textContent])), [
      ["CITATION Smi20 \\l 1042", "(Smith, 2020)"],
      ["CITATION 김철수19 \\l 1042", "(김철수, 2019)"],
    ]);
    await page.click(`${EDITOR} > p:last-of-type`);
    await menu(page, "bibliography-insert");
    await page.waitForSelector(`${EDITOR} nav[data-eo-toc-source="bibliography"] p`);
    await settled(page);
    const entries = await page.$$eval(`${EDITOR} nav[data-eo-toc-source="bibliography"] p`, (nodes) => nodes.map((p) => p.textContent));
    assert.deepEqual(entries, ["김철수 (2019). 정렬에 관하여. 질서 저널, 12(3), 45-67.", "Smith, J. (2020). Deep Work. Hanbit."]);
    const hang = await page.$eval(`${EDITOR} nav[data-eo-toc-source="bibliography"] p`, (p) => {
      const style = getComputedStyle(p);
      return [parseFloat(style.paddingLeft), parseFloat(style.textIndent)];
    });
    assert.deepEqual(hang, [48, -48], "the first line hangs out by the indent of the rest");
    const { opened, blocks } = await throughEngine(page);
    assert.equal(blocks.filter((b) => b.toc === 1 && b.tocSource?.kind === "bibliography").length, 2);
    assert.match(opened, /"bibliography":\{"style":"APA","sources":\[\{"tag":"(Smi20|김철수19)"/);
    assert.equal(opened.split('"fieldCode":"CITATION ').length - 1, 2, opened);
    assert.equal(opened.split('"tocSource":{"kind":"bibliography"').length - 1, 2, opened);
    assert.match(opened, /"text":"\(Smith, 2020\)"/);
  }],

  ["인용 스타일: IEEE numbers the citations and the entries and the engine keeps the style", async (page) => {
    await twoCitations(page);
    await page.click(`${EDITOR} > p:last-of-type`);
    await menu(page, "bibliography-insert");
    await page.waitForSelector(`${EDITOR} nav[data-eo-toc-source="bibliography"] p`);
    await menu(page, "cite-style-ieee");
    await settled(page);
    assert.deepEqual(await page.$$eval(`${EDITOR} [data-eo-field-code^="CITATION"]`, (n) => n.map((f) => f.textContent)), ["[1]", "[2]"]);
    const entries = await page.$$eval(`${EDITOR} nav[data-eo-toc-source="bibliography"] p`, (nodes) => nodes.map((p) => p.textContent));
    assert.deepEqual(entries.map((e) => e.slice(0, 4)), ["[1] ", "[2] "]);
    const { opened } = await throughEngine(page);
    assert.match(opened, /"bibliography":\{"style":"IEEE"/);
  }],

  ["원본 관리: deleting a source leaves its citation with the error text, with the real list and buttons", async (page) => {
    await twoCitations(page);
    await menu(page, "cite-manage");
    await page.waitForSelector("#doc-sources-dialog[open]");
    assert.equal(await page.$$eval("#doc-sources-list li", (n) => n.length), 2);
    await page.click("#doc-sources-list li:first-child");
    await page.click("#btn-doc-sources-delete");
    assert.equal(await page.$$eval("#doc-sources-list li", (n) => n.length), 1);
    await page.click("#doc-sources-dialog [data-dialog-close]");
    const texts = await page.$$eval(`${EDITOR} [data-eo-field-code^="CITATION"]`, (n) => n.map((f) => f.textContent));
    assert.equal(texts.filter((t) => t === "오류! 원본을 찾을 수 없습니다.").length, 1, texts.join("|"));
  }],

  ["WordArt: the gallery inserts a text box without outline whose run keeps the effects through the engine", async (page) => {
    await fill(page, ["본문 문단"]);
    await page.click(`${EDITOR} > p`);
    await menu(page, "insert-wordart");
    await page.waitForSelector("#doc-wa-gallery[open]");
    const count = await page.$$eval("#doc-wa-grid button", (n) => n.length);
    assert.ok(count >= 10, "the gallery lists the styles: " + count);
    // The preview draws the effects of the style (an outline and a shadow here).
    const preview = await page.$eval("#doc-wa-grid button:nth-child(8) span", (s) => [getComputedStyle(s).webkitTextStrokeWidth, getComputedStyle(s).textShadow]);
    assert.notEqual(preview[0], "0px", "the outline shows in the preview");
    await page.click("#doc-wa-grid button:nth-child(8)");
    await page.waitForSelector(`${EDITOR} .eo-textbox`);
    await settled(page);
    const look = await page.$eval(`${EDITOR} .eo-textbox`, (box) => {
      const run = box.querySelector("span");
      const style = getComputedStyle(run);
      return { border: getComputedStyle(box).borderTopWidth, text: box.textContent, stroke: style.webkitTextStrokeWidth, shadow: style.textShadow, size: style.fontSize };
    });
    assert.equal(look.border, "0px", "no outline on the box");
    assert.equal(look.text, "여기에 텍스트 입력");
    assert.notEqual(look.stroke, "0px");
    assert.ok(Math.abs(parseFloat(look.size) - (40 * 96) / 72) < 0.05, "40 pt text: " + look.size);
    const { opened } = await throughEngine(page);
    assert.match(opened, /"textBoxes":\[\{[^]*"textFillColor":"[0-9A-F]{6}"/);
    assert.match(opened, /"textOutlineColor":"FFFFFF"/);
    assert.match(opened, /"textShadow":true/);
  }],
];
