import assert from "node:assert/strict";

// The Pages window steps of PD-453 in a real WebKit: 섹션 나누기 on the real caret, 페이지 썸네일 beside the real page layout,
// 마스크 해제 and 원본 크기 on a real picture, and 템플릿으로 별도 저장 kept in the browser's storage across a reload.

const EDITOR = "#doc-editor";
const menu = (page, cmd) => page.evaluate((name) => document.querySelector(`.md-item[data-studio-menu-cmd="${name}"]`).click(), cmd);

async function asPagesWindow(page) {
  await page.evaluate(() => {
    document.getElementById("doc-editor").dataset.eoDocFlavor = "pages";
    window.__EASYOFFICE_ACTIVATE_MODULE__("DOC");
  });
  await page.waitForSelector('#app[data-doc-flavor="pages"]');
}

async function fill(page, texts) {
  await page.evaluate((lines) => {
    document.getElementById("doc-editor").replaceChildren(
      ...lines.map((text, i) => {
        const p = document.createElement("p");
        p.textContent = text;
        if (i > 0) p.dataset.eoBreak = "page";
        return p;
      })
    );
  }, texts);
}

// A real PNG of the given size, made by the page's own canvas, inserted as a picture and selected.
async function insertPicture(page, width, height) {
  await page.click(`${EDITOR} p`);
  await page.evaluate(async ([w, h]) => {
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    canvas.getContext("2d").fillRect(0, 0, w, h);
    const blob = await new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
    window.__EASYOFFICE_DOC_IMAGE_API__.insertImageBytes(new Uint8Array(await blob.arrayBuffer()), "표본.png");
  }, [width, height]);
  await page.waitForSelector(`${EDITOR} img.doc-inline-image`);
  await page.click(`${EDITOR} img.doc-inline-image`);
}

export const pagesPd453Steps = [
  ["Pages 섹션 나누기 splits the paragraph at the real caret and ends the section there", async (page) => {
    await asPagesWindow(page);
    await fill(page, ["앞뒤 본문"]);
    await page.click(`${EDITOR} p`);
    await page.evaluate(() => {
      const text = document.querySelector("#doc-editor p").firstChild;
      getSelection().setBaseAndExtent(text, 2, text, 2);
    });
    await menu(page, "section-break-next-page");
    const marked = await page.$$eval(`${EDITOR} > p[data-eo-section-break]`, (nodes) => nodes.map((p) => [p.dataset.eoSectionBreak, p.textContent]));
    assert.deepEqual(marked, [["nextPage", "앞뒤"]]);
    assert.equal(await page.$$eval(`${EDITOR} > p`, (nodes) => nodes.length), 2);
  }],

  ["Pages 페이지 썸네일 shows a card per page at the left, and a click goes to the page", async (page) => {
    await asPagesWindow(page);
    await fill(page, ["첫 쪽 글", "둘째 쪽 글", "셋째 쪽 글"]);
    await menu(page, "view-page-thumbnails");
    await page.waitForFunction(() => document.querySelectorAll("#pages-thumbs-list .pages-thumb").length === 3);
    const texts = await page.$$eval("#pages-thumbs-list .pages-thumb-paper", (nodes) => nodes.map((n) => n.textContent));
    assert.deepEqual(texts, ["첫 쪽 글", "둘째 쪽 글", "셋째 쪽 글"]);
    const boxes = await page.evaluate(() => {
      const box = (selector) => document.querySelector(selector).getBoundingClientRect().toJSON();
      return { pane: box("#pages-thumbs"), editor: box("#doc-editor"), ruler: box("#h-ruler") };
    });
    assert.ok(boxes.pane.width > 100 && boxes.pane.width < 200, `the column is about 148 px wide (${boxes.pane.width})`);
    assert.ok(boxes.editor.left >= boxes.pane.right - 1, "the page starts right of the column");
    assert.ok(boxes.ruler.left >= boxes.pane.right - 1, "the ruler starts right of the column");
    await page.click("#pages-thumbs-list .pages-thumb:nth-child(3)");
    await page.waitForFunction(() => document.querySelector('#pages-thumbs-list .pages-thumb[aria-current="page"]')?.dataset.page);
    await page.click("#btn-pages-thumbs-close");
    assert.equal(await page.$eval("#pages-thumbs", (el) => el.hidden), true);
  }],

  ["Pages 마스크 해제 and 원본 크기 work on a real picture", async (page) => {
    await asPagesWindow(page);
    await fill(page, ["본문"]);
    await insertPicture(page, 120, 60);
    const img = `${EDITOR} img.doc-inline-image`;
    await page.evaluate((selector) => {
      const el = document.querySelector(selector);
      const model = window.__EASYOFFICE_DOC_WORD_MODEL__;
      window.__EASYOFFICE_DOC_WORD_IMAGE__.applyLayout(el, { ...model.imageLayoutOf(el), crop: { left: 10000, top: 0, right: 20000, bottom: 5000 } });
      el.dataset.eoImageWidthEmu = String(10 * 9525);
      el.style.width = "10px";
    }, img);
    await menu(page, "image-mask-remove");
    assert.equal(await page.$eval(img, (el) => el.dataset.eoImageCrop ?? null), null, "the mask is off");
    assert.equal(await page.$eval(img, (el) => el.style.clipPath), "", "the picture shows whole again");
    await menu(page, "image-original-size");
    assert.equal(await page.$eval(img, (el) => el.dataset.eoImageWidthEmu), String(120 * 9525));
    assert.equal(await page.$eval(img, (el) => el.style.width), "120px");
  }],

  ["Pages 템플릿으로 별도 저장 keeps the template in the browser's storage across a reload", async (page) => {
    await asPagesWindow(page);
    await fill(page, ["보고서 제목", "본문 한 줄"]);
    await menu(page, "pages-template-save");
    await page.waitForSelector("#pages-template-dialog[open]");
    await page.fill("#pages-template-name", "WebKit 표본");
    await page.click("#btn-pages-template-add");
    await page.waitForFunction(() => !document.getElementById("pages-template-dialog").open);
    await page.reload();
    await page.waitForSelector(EDITOR);
    const kept = await page.evaluate(() => window.__EASYOFFICE_PAGES_TEMPLATES__.list().map((t) => [t.name, t.category, t.blocks.length]));
    assert.deepEqual(kept, [["WebKit 표본", "나의 템플릿", 2]]);
  }],
];
