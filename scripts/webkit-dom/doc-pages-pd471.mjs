import assert from "node:assert/strict";
import { paste } from "./support.mjs";

const docMenu = (page, cmd) => page.evaluate((c) => {
  const el = document.querySelector(`.md-item[data-studio-menu-cmd="${c}"]`);
  if (!el) throw new Error("missing menu item: " + c);
  el.click();
}, cmd);

export const docPagesPd471Steps = [
  ["DOC: design theme, reviewing pane, restrict editing, envelopes/labels and 5-tab options work in WebKit (PD-471)", async (page) => {
    await page.click("#doc-editor p");
    await page.keyboard.type("단계4 본문");

    // Design dialog applies theme & updates word meta
    await docMenu(page, "doc-design");
    await page.waitForSelector("#doc-design-dialog[open]");
    await page.evaluate(() => {
      const sel = document.getElementById("doc-design-theme");
      sel.value = "ion";
      sel.dispatchEvent(new Event("change", { bubbles: true }));
      document.getElementById("btn-doc-design-ok").click();
    });
    await page.waitForSelector("#doc-design-dialog[open]", { state: "hidden" });
    const themeName = await page.evaluate(() => JSON.parse(document.getElementById("doc-editor").dataset.eoWordMeta || "{}").docTheme?.name);
    assert.equal(themeName, "이온");

    // Reviewing pane toggles and switches orientation
    await docMenu(page, "doc-review-pane-toggle");
    assert.equal(await page.evaluate(() => document.getElementById("doc-review-pane").hidden), false);
    await docMenu(page, "doc-markup-simple");
    assert.equal(await page.evaluate(() => document.getElementById("doc-editor").dataset.eoMarkupMode), "simple");

    // Restrict editing locks contenteditable and stops cleanly
    await docMenu(page, "doc-restrict-editing");
    await page.waitForSelector("#doc-restrict-dialog[open]");
    await page.evaluate(() => {
      document.getElementById("doc-restrict-enable").checked = true;
      document.getElementById("doc-restrict-edit").value = "readOnly";
      document.getElementById("btn-doc-restrict-start").click();
    });
    await page.waitForSelector("#doc-restrict-dialog[open]", { state: "hidden" });
    assert.equal(await page.evaluate(() => document.getElementById("doc-editor").getAttribute("contenteditable")), "false");
    await docMenu(page, "doc-restrict-editing");
    await page.waitForSelector("#doc-restrict-dialog[open]");
    await page.click("#btn-doc-restrict-stop");
    await page.waitForSelector("#doc-restrict-dialog[open]", { state: "hidden" });
    assert.equal(await page.evaluate(() => document.getElementById("doc-editor").getAttribute("contenteditable")), "true");

    // Envelope insertion
    await docMenu(page, "doc-envelopes");
    await page.waitForSelector("#doc-envelope-label-dialog[open]");
    await page.fill("#doc-env-to", "수신인 주소");
    await page.click("#btn-doc-env-lbl-ok");
    await page.waitForSelector("#doc-envelope-label-dialog[open]", { state: "hidden" });
    assert.equal(await page.evaluate(() => Boolean(document.querySelector("#doc-editor .eo-envelope-block"))), true);

    // Options 5-tab navigation
    await docMenu(page, "doc-options");
    await page.waitForSelector("#doc-options-dialog[open]");
    await page.click('#doc-options-dialog [data-opt-tab="advanced"]');
    assert.equal(await page.evaluate(() => document.querySelector('#doc-options-dialog [data-opt-panel="advanced"]').hidden), false);
    await page.click("#btn-doc-opt-ok");
    await page.waitForSelector("#doc-options-dialog[open]", { state: "hidden" });
  }],

  ["Pages: textbox, mask with shape, object selection pane and layout view work in WebKit (PD-471)", async (page) => {
    await page.evaluate(() => {
      document.getElementById("app").dataset.docFlavor = "pages";
      document.getElementById("doc-editor").dataset.eoDocFlavor = "pages";
    });
    await page.click("#doc-editor p");
    await page.keyboard.type("Pages 문단");

    // Insert text box in Pages window
    await docMenu(page, "insert-textbox");
    assert.equal(await page.evaluate(() => Boolean(document.querySelector("#doc-editor .eo-textbox"))), true);

    // Paste image and apply shape mask
    const gif1x1 = "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
    await paste(page, { "text/html": `<p><img src="data:image/gif;base64,${gif1x1}"></p>`, "text/plain": "" });
    await page.waitForSelector("#doc-editor img.doc-inline-image");
    await page.click("#doc-editor img.doc-inline-image");
    await docMenu(page, "image-mask-shape");
    await page.waitForSelector("#doc-mask-shape-dialog[open]");
    await page.evaluate(() => {
      document.getElementById("doc-mask-shape-select").value = "ellipse";
      document.getElementById("btn-doc-mask-shape-ok").click();
    });
    await page.waitForSelector("#doc-mask-shape-dialog[open]", { state: "hidden" });
    const clip = await page.evaluate(() => getComputedStyle(document.querySelector("#doc-editor img.doc-inline-image")).clipPath);
    assert.match(clip, /ellipse\(/);

    // Selection pane shows both textbox and picture
    await docMenu(page, "doc-obj-select-pane");
    await page.waitForSelector("#doc-select-dialog[open]");
    assert.ok((await page.evaluate(() => document.getElementById("doc-select-list").children.length)) >= 2);
    await page.click('#doc-select-dialog [data-dialog-close]');
    await page.waitForSelector("#doc-select-dialog[open]", { state: "hidden" });

    // Layout view toggles dashed guide outline
    await docMenu(page, "pages-layout-view");
    assert.equal(await page.evaluate(() => document.getElementById("doc-editor").dataset.eoLayoutGuides), "true");
    const outlineStyle = await page.evaluate(() => getComputedStyle(document.getElementById("doc-editor")).outlineStyle);
    assert.equal(outlineStyle, "dashed");
  }],

  ["DOC: forms restriction allows real WebKit typing only in text form control, and real shape maskWithSelection preserves shape kind (PD-471)", async (page) => {
    await page.click("#doc-editor p");
    await page.keyboard.type("양식 테스트 ");

    // Insert a text box and a text form control
    await docMenu(page, "insert-textbox");
    await page.waitForSelector("#doc-editor .eo-textbox");
    await docMenu(page, "insert-form-control");
    await page.waitForSelector("#doc-form-dialog[open]");
    await page.evaluate(() => {
      const kind = document.getElementById("doc-form-kind");
      kind.value = "text";
      kind.dispatchEvent(new Event("change", { bubbles: true }));
      document.getElementById("doc-form-default").value = "초기값";
      document.getElementById("btn-doc-form-ok").click();
    });
    await page.waitForSelector("#doc-form-dialog[open]", { state: "hidden" });
    await page.waitForSelector('#doc-editor .eo-form-ctrl[data-eo-form="text"]');

    // Enable forms editing restriction
    await docMenu(page, "doc-restrict-editing");
    await page.waitForSelector("#doc-restrict-dialog[open]");
    await page.evaluate(() => {
      document.getElementById("doc-restrict-enable").checked = true;
      document.getElementById("doc-restrict-edit").value = "forms";
      document.getElementById("btn-doc-restrict-start").click();
    });
    await page.waitForSelector("#doc-restrict-dialog[open]", { state: "hidden" });

    // Real keyboard typing into textbox must be blocked
    const tbBefore = await page.locator("#doc-editor .eo-textbox").innerText();
    await page.click("#doc-editor .eo-textbox");
    await page.keyboard.type("금지입력");
    assert.equal(await page.locator("#doc-editor .eo-textbox").innerText(), tbBefore);

    // Real keyboard typing into text form control must succeed
    await page.click('#doc-editor .eo-form-ctrl[data-eo-form="text"]');
    await page.keyboard.type("허용입력");
    const formAfter = await page.locator('#doc-editor .eo-form-ctrl[data-eo-form="text"]').innerText();
    assert.ok(formAfter.includes("허용입력"), "expected text form control to accept typing, got: " + formAfter);

    // Unlock protection, click editor body, paste image, create real diamond shape via dialog, and mask with selection
    await docMenu(page, "doc-restrict-editing");
    await page.waitForSelector("#doc-restrict-dialog[open]");
    await page.click("#btn-doc-restrict-stop");
    await page.waitForSelector("#doc-restrict-dialog[open]", { state: "hidden" });

    await page.click("#doc-editor p");
    const gif1x1 = "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
    await paste(page, { "text/html": `<p><img src="data:image/gif;base64,${gif1x1}"></p>`, "text/plain": "" });
    await page.waitForSelector("#doc-editor img.doc-inline-image");

    await page.evaluate(() => {
      window.__EASYOFFICE_DOC_OBJECT_LAYER__ && document.querySelector('#doc-shape-dialog');
    });
    await docMenu(page, "insert-shape");
    await page.waitForSelector("#doc-shape-dialog[open]");
    await page.evaluate(() => {
      const sel = document.getElementById("doc-shape-type");
      sel.value = "diamond";
      sel.dispatchEvent(new Event("change", { bubbles: true }));
      document.getElementById("btn-doc-shape-ok").click();
    });
    await page.waitForSelector("#doc-shape-dialog[open]", { state: "hidden" });
    await page.waitForSelector("#doc-editor figure.eo-doc-shape");

    await page.evaluate(() => {
      document.getElementById("app").dataset.docFlavor = "pages";
      document.getElementById("doc-editor").dataset.eoDocFlavor = "pages";
      const img = document.querySelector("#doc-editor img.doc-inline-image");
      const fig = document.querySelector("#doc-editor figure.eo-doc-shape");
      window.__EASYOFFICE_DOC_OBJECT_LAYER__.setMultiSelection([img, fig], document.getElementById("doc-editor"));
    });
    await docMenu(page, "image-mask-selection");
    const maskKind = await page.evaluate(() => document.querySelector("#doc-editor img.doc-inline-image")?.dataset?.eoImageMask);
    assert.equal(maskKind, "diamond");
    assert.equal(await page.evaluate(() => document.querySelector("#doc-editor figure.eo-doc-shape")), null);
  }],
];
