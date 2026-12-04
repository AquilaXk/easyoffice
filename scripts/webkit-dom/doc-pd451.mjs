import assert from "node:assert/strict";

// The document steps of PD-451 in a real WebKit against the real engine: the table of figures and the index on the real page layout
// (the page numbers come from the layout), their save and reopen through the engine, the line break and the line number switch, and
// the tracked changes accepted, rejected and walked with the real caret.

const EDITOR = "#doc-editor";
const menu = (page, cmd) => page.evaluate((name) => document.querySelector(`.md-item[data-studio-menu-cmd="${name}"]`).click(), cmd);

// The payload of the editor through the engine: the saved docx and what the engine reads back from it, as the open JSON text.
const throughEngine = (page) =>
  page.evaluate(async () => {
    const blocks = window.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(document.getElementById("doc-editor"));
    const call = async (command, payload) => {
      const response = await fetch("/api/ipc", {
        method: "POST",
        headers: { "Content-Type": "application/json", "X-EasyOffice-Ipc": "1" },
        body: JSON.stringify({ command, payload: JSON.stringify(payload) }),
      });
      if (!response.ok) throw new Error("ipc " + response.status + " " + (await response.text()));
      return response.json();
    };
    const saved = await call("convert_document_format", { targetFormat: "docx", blocks });
    const opened = await call("convert_document_format", { action: "decode", fileName: "x.docx", sourceBase64: saved.convertedBase64 });
    return { blocks, opened: JSON.stringify(opened) };
  });

async function fill(page, texts) {
  await page.evaluate((lines) => {
    const editor = document.getElementById("doc-editor");
    editor.replaceChildren(
      ...lines.map((text) => {
        const p = document.createElement("p");
        p.textContent = text;
        return p;
      })
    );
  }, texts);
}

async function addCaption(page, index, text) {
  await page.click(`${EDITOR} > p:nth-child(${index})`);
  await menu(page, "insert-caption");
  await page.fill("#doc-cap-text", text);
  await page.click("#btn-doc-cap-ok");
  await page.waitForFunction(() => !document.getElementById("doc-caption-dialog").open);
}

export const docPd451Steps = [
  ["그림 목차 삽입: the entries show the pages of the layout, and the engine reads the TOC \\c field back with its label", async (page) => {
    await fill(page, ["첫째", "둘째", "셋째"]);
    await addCaption(page, 1, "그림 1. 처음");
    await addCaption(page, 3, "그림 2. 다음");
    await page.click(`${EDITOR} > p:last-of-type`);
    await menu(page, "insert-figures");
    await page.waitForSelector("#doc-figures-dialog[open]");
    assert.equal(await page.inputValue("#doc-fig-label"), "그림");
    await page.click("#btn-doc-fig-ok");
    await page.waitForSelector(`${EDITOR} nav[data-eo-toc-source="captions:그림"] p[data-eo-toc-page]`);
    const entries = await page.$$eval(`${EDITOR} nav[data-eo-toc-source="captions:그림"] p`, (nodes) => nodes.map((p) => [p.textContent, p.dataset.eoTocPage, p.dataset.eoTocDots]));
    assert.deepEqual(entries, [["그림 1. 처음", "1", "true"], ["그림 2. 다음", "1", "true"]]);
    const { opened } = await throughEngine(page);
    assert.equal(opened.split('"tocSource":{"kind":"captions","label":"그림","switches":"\\\\h \\\\z"}').length - 1, 2, opened);
    assert.match(opened, /"tocPage":1,"tocDots":true/);
    assert.equal((opened.match(/"caption":true,[^}]*"bookmark":\d+|"bookmark":\d+[^}]*"caption":true/g) ?? []).length, 2, opened);
  }],

  ["항목 표시 and 색인 삽입: the marks are fields, the index is sorted with its letter lines and survives the engine", async (page) => {
    await fill(page, ["사과와 배와 가지", "끝"]);
    const select = (from, to) =>
      page.evaluate(([a, b]) => {
        const node = document.querySelector("#doc-editor p").firstChild;
        const range = document.createRange();
        range.setStart(node, a);
        range.setEnd(node, b);
        const selection = getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
      }, [from, to]);
    // The marks are made from the end back, so the offsets of the text before them hold.
    for (const [from, to, word] of [[7, 9, "가지"], [4, 5, "배"], [0, 2, "사과"]]) {
      await select(from, to);
      await menu(page, "index-mark");
      await page.waitForSelector("#doc-xe-dialog[open]");
      assert.equal(await page.inputValue("#doc-xe-main"), word, "the selection is the main entry");
      await page.click("#btn-doc-xe-mark");
      await page.waitForFunction(() => !document.getElementById("doc-xe-dialog").open);
    }
    assert.equal(await page.$$eval(`${EDITOR} [data-eo-field-code^="XE"]`, (n) => n.length), 3);
    assert.equal(await page.$eval(`${EDITOR} [data-eo-field-code^="XE"]`, (el) => getComputedStyle(el).display), "none", "a mark shows only with the format marks on");
    await page.click(`${EDITOR} > p:last-of-type`);
    await menu(page, "index-insert");
    await page.waitForSelector("#doc-index-dialog[open]");
    await page.click("#btn-doc-idx-ok");
    await page.waitForSelector(`${EDITOR} nav[data-eo-toc-source="index:1:1"]`);
    const lines = await page.$$eval(`${EDITOR} nav[data-eo-toc-source^="index:"] p`, (nodes) => nodes.map((p) => [p.dataset.eoToc, p.textContent.replaceAll("\t", "→")]));
    assert.deepEqual(lines, [["10", "ㄱ"], ["1", "가지→1"], ["10", "ㅂ"], ["1", "배→1"], ["10", "ㅅ"], ["1", "사과→1"]]);
    const { opened, blocks } = await throughEngine(page);
    assert.equal(blocks.flatMap((b) => b.runs ?? []).filter((r) => /^XE /.test(r.fieldCode ?? "")).length, 3);
    assert.equal(opened.split('"tocSource":{"kind":"index","columns":1,"rightAlign":true,"switches":').length - 1, 6, opened);
    assert.equal(opened.split('"fieldCode":"XE ').length - 1, 3, opened);
    assert.match(opened, /"text":"가지\\t1"/);
  }],

  ["텍스트 줄 바꿈 and 현재 단락에서 사용 안 함 act on the caret of the page and reach the engine", async (page) => {
    await fill(page, ["가나다", "라마바"]);
    await page.click(`${EDITOR} > p:first-child`);
    await page.evaluate(() => {
      const range = document.createRange();
      range.setStart(document.querySelector("#doc-editor > p").firstChild, 1);
      range.collapse(true);
      getSelection().removeAllRanges();
      getSelection().addRange(range);
    });
    await menu(page, "layout-text-wrap-break");
    assert.equal(await page.$$eval(`${EDITOR} > p:first-child br`, (n) => n.length), 1, await page.textContent("#status-command-feedback"));
    await menu(page, "layout-linenumbers-suppress");
    const { opened, blocks } = await throughEngine(page);
    assert.equal(blocks[0].suppressLineNumbers, true);
    assert.equal(blocks[1].suppressLineNumbers, undefined);
    assert.equal(opened.split('"suppressLineNumbers":true').length - 1, 1, opened);
    assert.match(opened, /"text":"가\\n나다"/);
  }],

  ["수락, 거부, 이전 and 다음 follow the real caret over tracked changes", async (page) => {
    await page.evaluate(() => {
      const editor = document.getElementById("doc-editor");
      const p = document.createElement("p");
      const make = (tag, id, text) => {
        const el = document.createElement(tag);
        el.className = tag === "del" ? "eo-rev-del" : "eo-rev-ins";
        Object.assign(el.dataset, { eoRevId: String(id), eoRevAuthor: "나", eoRevDate: "2026-12-05" });
        el.textContent = text;
        return el;
      };
      p.append("앞 ", make("ins", 1, "하나"), " 중간 ", make("del", 2, "둘"), " 뒤 ", make("ins", 3, "셋"));
      editor.replaceChildren(p);
    });
    const caretIn = () => page.evaluate(() => {
      const node = getSelection().anchorNode;
      const el = node?.nodeType === 1 ? node : node?.parentElement;
      return el?.closest("[data-eo-rev-id]")?.dataset.eoRevId ?? null;
    });
    await page.click(`${EDITOR} p`, { position: { x: 2, y: 8 } });
    await menu(page, "review-next");
    assert.equal(await caretIn(), "1");
    await menu(page, "review-next");
    assert.equal(await caretIn(), "2");
    await menu(page, "review-prev");
    assert.equal(await caretIn(), "1");
    await menu(page, "review-accept");
    assert.equal(await page.$$eval(`${EDITOR} ins[data-eo-rev-id="1"]`, (n) => n.length), 0, "the insertion is plain text now");
    assert.equal(await caretIn(), "2", "the caret goes on to the next change");
    await menu(page, "review-reject");
    assert.equal(await page.$$eval(`${EDITOR} del`, (n) => n.length), 0, "the rejected deletion is text again");
    assert.equal(await page.$eval(`${EDITOR} p`, (p) => p.textContent), "앞 하나 중간 둘 뒤 셋");
    assert.equal(await page.$$eval(`${EDITOR} ins[data-eo-rev-id="3"]`, (n) => n.length), 1);
  }],
];
