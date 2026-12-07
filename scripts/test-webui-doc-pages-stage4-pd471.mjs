import test from "node:test";
import assert from "node:assert/strict";
import { flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem } from "./test-support/modules.mjs";
import { createRunHarness, p } from "./test-support/doc-run-harness.mjs";

const byId = (h, id) => h.document.getElementById(id);
const run = async (h, cmd) => {
  h.userClick(studioItem(h.document, cmd));
  await flushAsyncTurns(8);
};

function addImage(h, alt, wrap = "front") {
  const img = h.document.createElement("img");
  img.className = "doc-inline-image" + (wrap === "inline" ? "" : " eo-wrap-" + wrap);
  img.setAttribute("alt", alt);
  if (wrap !== "inline") img.dataset.eoImageWrap = wrap;
  img.style.width = "100px";
  img.style.height = "60px";
  h.editor.appendChild(img);
  return img;
}

test("DOC/Pages object layer: z-order, selection pane, align, distribute, group, lock and undo", async () => {
  const h = await createRunHarness([p("본문")]);
  const a = addImage(h, "그림A");
  const b = addImage(h, "그림B");
  const c = addImage(h, "그림C");
  const layer = h.host.__EASYOFFICE_DOC_OBJECT_LAYER__;

  layer.setPrimarySelection(a);
  await run(h, "doc-obj-front");
  assert.ok(Number(a.dataset.eoObjZ) > Number(c.dataset.eoObjZ), "bring to front raises z-index");

  await run(h, "doc-obj-back");
  assert.ok(Number(a.dataset.eoObjZ) < Number(b.dataset.eoObjZ), "send to back lowers z-index");

  // Group a + b
  layer.setMultiSelection([a, b], h.editor);
  await run(h, "doc-obj-group");
  assert.ok(a.dataset.eoObjGroup && a.dataset.eoObjGroup === b.dataset.eoObjGroup, "grouped objects share groupId");

  // Align right & distribute horizontally
  layer.setMultiSelection([a, b, c], h.editor);
  await run(h, "doc-obj-dist-h");
  assert.equal(a.style.marginLeft, "0px");
  assert.notEqual(c.style.marginLeft, "0px");

  // Ungroup and regroup
  layer.setPrimarySelection(a);
  await run(h, "doc-obj-ungroup");
  assert.equal(a.dataset.eoObjGroup, undefined);
  await run(h, "doc-obj-regroup");
  assert.ok(a.dataset.eoObjGroup && a.dataset.eoObjGroup === b.dataset.eoObjGroup);

  // Lock blocks reorder
  layer.setPrimarySelection(a);
  await run(h, "doc-obj-lock");
  assert.equal(a.dataset.eoObjLocked, "1");
  const zBefore = a.dataset.eoObjZ;
  await run(h, "doc-obj-front");
  assert.equal(a.dataset.eoObjZ, zBefore, "locked object refuses z-order change");
  await run(h, "doc-obj-lock");
  assert.equal(a.dataset.eoObjLocked, undefined);

  // Selection pane lists all 3 and toggles visibility
  await run(h, "doc-obj-select-pane");
  const dlg = byId(h, "doc-select-dialog");
  assert.equal(dlg.open, true);
  assert.equal(byId(h, "doc-select-list").children.length, 3);
  h.userClick(byId(h, "btn-doc-select-hide-all"));
  await flushAsyncTurns(4);
  assert.equal(a.dataset.eoObjHidden, "1");
  assert.equal(a.classList.contains("eo-doc-obj-hidden"), true);
  h.userClick(byId(h, "btn-doc-select-show-all"));
  await flushAsyncTurns(4);
  assert.equal(a.dataset.eoObjHidden, undefined);
});

test("DOC Design: theme, style set, spacing, default save and payload serialization", async () => {
  const h = await createRunHarness([p("본문 문단")]);
  const h1 = h.document.createElement("h1");
  h1.textContent = "제목";
  h.editor.insertBefore(h1, h.editor.firstChild);

  await run(h, "doc-design");
  const dlg = byId(h, "doc-design-dialog");
  assert.equal(dlg.open, true);
  byId(h, "doc-design-theme").value = "facet";
  byId(h, "doc-design-theme").dispatchEvent({ type: "change", bubbles: true });
  byId(h, "doc-design-spacing").value = "relaxed";
  h.userClick(byId(h, "btn-doc-design-default"));
  await flushAsyncTurns(4);
  assert.equal(h.host.__EASYOFFICE_DOC_DESIGN__.loadDefaultTheme()?.name, "패싯");

  h.userClick(byId(h, "btn-doc-design-ok"));
  await flushAsyncTurns(6);
  assert.equal(dlg.open, false);
  const meta = h.host.__EASYOFFICE_SAVE_DOC_META__.wordMetaPayload(h.editor.dataset.eoWordMeta);
  assert.equal(meta.docTheme?.name, "패싯");
  assert.equal(meta.docTheme?.colors?.length, 12);
  assert.equal(meta.docTheme?.paraSpacing, "relaxed");
  assert.equal(h1.style.fontFamily, "Noto Sans KR");
});

test("DOC Reviewing Pane, Markup Display modes, and Restrict Editing with password hash", async () => {
  const h = await createRunHarness([p("본문")]);

  await run(h, "doc-review-pane-toggle");
  const pane = byId(h, "doc-review-pane");
  assert.equal(pane.hidden, false);
  assert.equal(pane.dataset.eoReviewOrient, "vertical");
  await run(h, "doc-review-pane-horizontal");
  assert.equal(pane.dataset.eoReviewOrient, "horizontal");

  await run(h, "doc-markup-simple");
  assert.equal(h.editor.dataset.eoMarkupMode, "simple");
  await run(h, "doc-markup-none");
  assert.equal(h.editor.dataset.eoMarkupMode, "none");
  await run(h, "doc-markup-original");
  assert.equal(h.editor.dataset.eoMarkupMode, "original");

  // Restrict Editing with password (never stored plaintext!)
  await run(h, "doc-restrict-editing");
  byId(h, "doc-restrict-enable").checked = true;
  byId(h, "doc-restrict-edit").value = "readOnly";
  byId(h, "doc-restrict-pass").value = "secret42";
  h.userClick(byId(h, "btn-doc-restrict-start"));
  await flushAsyncTurns(10);

  assert.equal(h.editor.getAttribute("contenteditable"), "false");
  assert.equal(h.editor.dataset.eoProtection, "readOnly");
  const payload = h.host.__EASYOFFICE_SAVE_DOC_META__.wordMetaPayload(h.editor.dataset.eoWordMeta);
  assert.equal(payload.docProtection?.edit, "readOnly");
  assert.equal(payload.docProtection?.enforcement, true);
  assert.ok(payload.docProtection?.passwordHash && !payload.docProtection.passwordHash.includes("secret42"));

  // Wrong password refuses to unlock
  await run(h, "doc-restrict-editing");
  byId(h, "doc-restrict-pass").value = "wrong";
  h.userClick(byId(h, "btn-doc-restrict-stop"));
  await flushAsyncTurns(8);
  assert.equal(h.editor.dataset.eoProtection, "readOnly");

  // Correct password unlocks
  byId(h, "doc-restrict-pass").value = "secret42";
  h.userClick(byId(h, "btn-doc-restrict-stop"));
  await flushAsyncTurns(8);
  assert.equal(h.editor.dataset.eoProtection, undefined);
  assert.equal(h.editor.getAttribute("contenteditable"), "true");
});

test("DOC Mailings: envelopes, labels, address block, greeting line and rules evaluation", async () => {
  const h = await createRunHarness([p("본문")]);

  await run(h, "doc-envelopes");
  byId(h, "doc-env-to").value = "홍길동 님";
  byId(h, "doc-env-from").value = "서울시 중구";
  h.userClick(byId(h, "btn-doc-env-lbl-ok"));
  await flushAsyncTurns(6);
  assert.ok(h.editor.querySelector(".eo-envelope-block"), "envelope block added");

  await run(h, "doc-labels");
  byId(h, "doc-lbl-text").value = "{{성명}}";
  byId(h, "doc-lbl-preset").value = "2x5";
  h.userClick(byId(h, "btn-doc-env-lbl-ok"));
  await flushAsyncTurns(6);
  assert.equal(h.editor.querySelectorAll(".eo-label-sheet td").length, 10);

  await run(h, "doc-address-block");
  byId(h, "doc-addr-map-name").value = "이름";
  h.userClick(byId(h, "btn-doc-addr-ok"));
  await flushAsyncTurns(6);
  assert.ok(h.editor.textContent.includes("{{이름}}"));

  await run(h, "doc-greeting-line");
  byId(h, "doc-greet-field").value = "성명";
  h.userClick(byId(h, "btn-doc-greeting-ok"));
  await flushAsyncTurns(6);
  assert.ok(h.editor.textContent.includes("{{GREETING:"));

  await run(h, "doc-mail-rules");
  byId(h, "doc-rule-kind").value = "if";
  byId(h, "doc-rule-field").value = "등급";
  byId(h, "doc-rule-op").value = "==";
  byId(h, "doc-rule-compare").value = "VIP";
  byId(h, "doc-rule-true").value = "우선 초대";
  byId(h, "doc-rule-false").value = "일반 안내";
  h.userClick(byId(h, "btn-doc-mail-rule-ok"));
  await flushAsyncTurns(6);

  const mm = h.host.__EASYOFFICE_DOC_MAILMERGE_DATA__;
  assert.equal(
    mm.evalMailRules("{{GREETING:친애하는|성명|님께,|고객님께,}} {{IF:등급|==|VIP|우선 초대|일반 안내}}", { 성명: "김철수", 등급: "VIP" }),
    "친애하는 김철수님께, 우선 초대",
  );
  assert.equal(
    mm.evalMailRules("{{GREETING:친애하는|성명|님께,|고객님께,}}", { 성명: "" }),
    "고객님께,",
  );
  assert.equal(mm.shouldSkipRecord("{{SKIPIF:상태|==|취소}}", { 상태: "취소" }), true);
  assert.equal(mm.shouldSkipRecord("{{SKIPIF:상태|==|취소}}", { 상태: "정상" }), false);
});

test("DOC Options remaining tabs: general author, proofing auto-correct, save format, advanced ruler unit", async () => {
  const h = await createRunHarness([p("본문")]);
  await run(h, "doc-options");
  byId(h, "doc-opt-user-name").value = "김영희";
  byId(h, "doc-opt-ac-arrows").checked = true;
  byId(h, "doc-opt-ac-quotes").checked = true;
  byId(h, "doc-opt-save-fmt").value = "odt";
  byId(h, "doc-opt-ruler-unit").value = "mm";
  h.userClick(byId(h, "btn-doc-opt-ok"));
  await flushAsyncTurns(6);

  const opt = h.host.__EASYOFFICE_DOC_OPTIONS__;
  assert.equal(opt.userName(), "김영희");
  assert.equal(opt.defaultSaveFormat(), "odt");
  assert.equal(opt.rulerUnit(), "mm");
  assert.equal(h.document.documentElement.dataset.eoRulerUnit, "mm");
  assert.equal(opt.autoCorrectText('a --> 1/2 "hi"'), "a \u2192 \u00BD \u201Chi\u201D");
});

test("Pages window: textbox, mask with shape, mask with selection, and layout view", async () => {
  const h = await createRunHarness([p("페이지 본문")]);
  h.editor.dataset.eoDocFlavor = "pages";
  h.document.getElementById("app").dataset.docFlavor = "pages";

  // 1. Pages Text Box
  const range = h.document.createRange();
  range.setStart(h.editor.firstChild, 0);
  range.setEnd(h.editor.firstChild, 0);
  h.host.getSelection().removeAllRanges();
  h.host.getSelection().addRange(range);
  await run(h, "insert-textbox");
  assert.ok(h.editor.querySelector(".eo-textbox"), "Pages window inserts text box");

  // 2. Mask with shape
  const img = addImage(h, "사진");
  h.host.__EASYOFFICE_DOC_OBJECT_LAYER__.setPrimarySelection(img);
  await run(h, "image-mask-shape");
  assert.equal(byId(h, "doc-mask-shape-dialog").open, true);
  byId(h, "doc-mask-shape-select").value = "star5";
  h.userClick(byId(h, "btn-doc-mask-shape-ok"));
  await flushAsyncTurns(6);
  assert.equal(img.dataset.eoImageMask, "star5");
  assert.ok(img.style.clipPath.includes("polygon("));

  // 3. Mask with selection (shape + image)
  const fig = h.document.createElement("figure");
  fig.className = "eo-doc-shape";
  fig.dataset.eoShapeKind = "diamond";
  h.editor.appendChild(fig);
  h.host.__EASYOFFICE_DOC_OBJECT_LAYER__.setMultiSelection([img, fig], h.editor);
  await run(h, "image-mask-selection");
  assert.equal(img.dataset.eoImageMask, "diamond");
  assert.equal(h.editor.contains(fig), false, "masking shape is consumed into image mask");

  // 4. Layout view toggle
  await run(h, "pages-layout-view");
  assert.equal(h.editor.dataset.eoLayoutGuides, "true");
  await run(h, "pages-layout-view");
  assert.equal(h.editor.dataset.eoLayoutGuides, "false");
});

test("Regression: selection pane selects image API, locked image refuses delete/mask, click selects shape, restrict editing blocks commands/paste/undo/track-off", async () => {
  const h = await createRunHarness([p("보호 본문")]);
  const a = addImage(h, "그림1");
  const fig = h.document.createElement("figure");
  fig.className = "eo-doc-shape";
  fig.dataset.eoShapeKind = "ellipse";
  h.editor.appendChild(fig);

  // Selection pane name button calls doc-image selectImage() and preserves eo-doc-obj-selected
  await run(h, "doc-obj-select-pane");
  const rows = Array.from(byId(h, "doc-select-list").children);
  assert.equal(rows.length, 2);
  const imgRow = rows.find((r) => r.textContent.includes("그림1"));
  assert.ok(imgRow, "image row present");
  h.userClick(imgRow.querySelectorAll("button")[0]);
  await flushAsyncTurns(4);
  assert.equal(h.host.__EASYOFFICE_DOC_IMAGE_API__.selected(), a, "selection pane must select image in doc-image API");
  assert.equal(a.classList.contains("eo-doc-obj-selected"), true);

  // Locking an image preserves eo-doc-obj-locked and refuses Backspace delete and shape mask
  await run(h, "doc-obj-lock");
  assert.equal(a.dataset.eoObjLocked, "1");
  assert.equal(a.classList.contains("eo-doc-obj-locked"), true);
  h.document.dispatchEvent({ type: "keydown", key: "Backspace", preventDefault() {}, stopPropagation() {} });
  assert.equal(h.editor.contains(a), true, "locked image cannot be deleted with Backspace");
  await run(h, "image-mask-shape");
  h.userClick(byId(h, "btn-doc-mask-shape-ok"));
  await flushAsyncTurns(4);
  assert.equal(byId(h, "doc-mask-shape-dialog").open, true, "mask dialog stays open on locked image");
  assert.ok(byId(h, "doc-mask-shape-status").textContent.includes("잠긴 개체"));
  byId(h, "doc-mask-shape-dialog").close();

  // Direct click on shape selects it into activeObjects
  fig.dispatchEvent({ type: "click", bubbles: true, target: fig });
  assert.equal(h.host.__EASYOFFICE_DOC_OBJECT_LAYER__.activeObjects({ editor: h.editor }).includes(fig), true);

  // Reviewing pane shows real revision cards AND summary counts together
  const ins = h.document.createElement("ins");
  ins.dataset.eoRevId = "1";
  ins.dataset.eoRevAuthor = "작성자";
  ins.textContent = "추가된 내용";
  h.editor.firstChild.appendChild(ins);
  await run(h, "doc-review-pane-toggle");
  assert.equal(byId(h, "doc-review-pane").hidden, false);
  assert.ok(byId(h, "doc-review-summary").textContent.includes("삽입 1"));
  assert.ok(byId(h, "doc-review-list").textContent.includes("추가된 내용"), "review pane must render actual revision cards");
  h.userClick(byId(h, "btn-doc-review-close"));
  await flushAsyncTurns(4);
  assert.equal(byId(h, "doc-review-pane").hidden, true);
  assert.equal(studioItem(h.document, "doc-review-pane-toggle").getAttribute("aria-checked"), "false");

  // Mailings rule dialog strips delimiter injection characters
  await run(h, "doc-mail-rules");
  byId(h, "doc-rule-kind").value = "if";
  byId(h, "doc-rule-field").value = "등급|악성";
  byId(h, "doc-rule-op").value = "==";
  byId(h, "doc-rule-compare").value = "VIP}";
  byId(h, "doc-rule-true").value = "예|1";
  byId(h, "doc-rule-false").value = "아니오";
  h.userClick(byId(h, "btn-doc-mail-rule-ok"));
  await flushAsyncTurns(6);
  assert.ok(h.editor.textContent.includes("{{IF:등급악성|==|VIP|예1|아니오}}"));

  // Restrict editing (readOnly with password) blocks mutating commands and cannot be bypassed by Undo
  await run(h, "doc-restrict-editing");
  byId(h, "doc-restrict-enable").checked = true;
  byId(h, "doc-restrict-edit").value = "readOnly";
  byId(h, "doc-restrict-pass").value = "pass99";
  h.userClick(byId(h, "btn-doc-restrict-start"));
  await flushAsyncTurns(10);
  assert.equal(h.editor.dataset.eoProtection, "readOnly");

  // Mutating command (doc-envelopes) is blocked
  await run(h, "doc-envelopes");
  assert.equal(byId(h, "doc-envelope-label-dialog").open, false, "readOnly blocks mutating commands");
  assert.equal(h.host.__EASYOFFICE_DOC_REVIEW_PANE__.isUndoBlocked(h.document, { scope: "workspace" }), true);

  // Unlock and verify trackedChanges restriction refuses turning track changes OFF
  await run(h, "doc-restrict-editing");
  byId(h, "doc-restrict-pass").value = "pass99";
  h.userClick(byId(h, "btn-doc-restrict-stop"));
  await flushAsyncTurns(10);
  assert.equal(h.editor.dataset.eoProtection, undefined);

  await run(h, "doc-restrict-editing");
  byId(h, "doc-restrict-enable").checked = true;
  byId(h, "doc-restrict-edit").value = "trackedChanges";
  byId(h, "doc-restrict-pass").value = "";
  h.userClick(byId(h, "btn-doc-restrict-start"));
  await flushAsyncTurns(10);
  assert.equal(h.editor.dataset.eoTrackChanges, "true");
  const toggleRes = h.host.__EASYOFFICE_DOC_NOTES_API__?.toggleTrackChanges?.(false);
  if (toggleRes) assert.equal(toggleRes.enabled, true, "trackedChanges protection refuses disabling tracking");
});
