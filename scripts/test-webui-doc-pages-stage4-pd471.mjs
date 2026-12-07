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

  // 3. Mask with selection (shape + image) — uses real `dataset.eoShape` written by `renderDocShapeInto`
  const fig = h.document.createElement("figure");
  fig.className = "eo-doc-shape";
  fig.dataset.eoShape = "diamond";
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
  fig.dataset.eoShape = "ellipse";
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

test("Regression: restrict editing blocks editable descendants, form/shape/chart/image handles, comments/reviews, select pane, toolbar/find-replace/table clicks, and preserves trackedChanges across undo without blocking other modules", async () => {
  const h = await createRunHarness([p("보호 문서 본문")]);
  const reviewPane = h.host.__EASYOFFICE_DOC_REVIEW_PANE__;
  const notesApi = h.host.__EASYOFFICE_DOC_NOTES_API__;
  const formApi = h.host.__EASYOFFICE_DOC_FORM_CONTROLS__;
  const wordImg = h.host.__EASYOFFICE_DOC_WORD_IMAGE__;
  const imgApi = h.host.__EASYOFFICE_DOC_IMAGE_API__;

  // Insert editable descendants: textbox, shape with caption, text form control, checkbox form control, chart, image, table
  const tb = h.document.createElement("div");
  tb.className = "eo-textbox";
  tb.setAttribute("contenteditable", "true");
  tb.textContent = "상자";
  h.editor.appendChild(tb);

  const shape = h.document.createElement("figure");
  shape.className = "eo-doc-shape";
  shape.dataset.eoShape = "triangle";
  const shapeText = h.document.createElement("p");
  shapeText.className = "eo-doc-shape-text";
  shapeText.setAttribute("contenteditable", "true");
  shapeText.textContent = "도형 글자";
  shape.appendChild(shapeText);
  h.editor.appendChild(shape);

  const chart = h.document.createElement("figure");
  chart.className = "eo-doc-chart";
  chart.dataset.eoChart = "column";
  h.editor.appendChild(chart);

  const textForm = h.document.createElement("span");
  formApi.applyControlToElement(textForm, { kind: "text", name: "T1", value: "값", defaultText: "값" });
  const checkForm = h.document.createElement("span");
  formApi.applyControlToElement(checkForm, { kind: "checkbox", name: "C1", checked: false, label: "동의" });
  h.editor.firstChild.appendChild(textForm);
  h.editor.firstChild.appendChild(checkForm);

  const img = addImage(h, "보호그림");
  imgApi.selectImage(img);

  // Add a comment and a tracked revision before restricting
  notesApi.addComment("기존 메모", "작성자", "2026-12-07");
  const commentCardId = Number(h.editor.querySelector("[data-eo-comments] > article")?.dataset?.eoCommentId);
  assert.ok(commentCardId >= 1);
  const ins = h.document.createElement("ins");
  ins.dataset.eoRevId = "9";
  ins.dataset.eoRevAuthor = "작성자";
  ins.textContent = "추적삽입";
  h.editor.firstChild.appendChild(ins);

  // Add inline table with row/merge buttons
  const tbl = h.document.createElement("table");
  const tbody = h.document.createElement("tbody");
  tbody.id = "doc-table-body";
  const tr = h.document.createElement("tr");
  tr.id = "doc-table-sum-row";
  const td1 = h.document.createElement("td");
  td1.textContent = "A";
  const td2 = h.document.createElement("td");
  td2.textContent = "B";
  tr.appendChild(td1);
  tr.appendChild(td2);
  tbody.appendChild(tr);
  tbl.appendChild(tbody);
  const addRowBtn = h.document.createElement("button");
  addRowBtn.id = "btn-doc-add-row";
  const mergeBtn = h.document.createElement("button");
  mergeBtn.id = "btn-doc-merge-toggle";
  tbl.appendChild(addRowBtn);
  tbl.appendChild(mergeBtn);
  h.editor.appendChild(tbl);

  // 1) Apply readOnly restriction
  await run(h, "doc-restrict-editing");
  byId(h, "doc-restrict-enable").checked = true;
  byId(h, "doc-restrict-edit").value = "readOnly";
  byId(h, "doc-restrict-pass").value = "pw1";
  h.userClick(byId(h, "btn-doc-restrict-start"));
  await flushAsyncTurns(10);

  // Descendants disabled under readOnly
  assert.equal(tb.getAttribute("contenteditable"), "false", "textbox contenteditable must be false in readOnly");
  assert.equal(shapeText.getAttribute("contenteditable"), "false", "shape text contenteditable must be false in readOnly");
  assert.equal(textForm.getAttribute("contenteditable"), "false", "text form control contenteditable must be false in readOnly");

  // Form click & dblclick blocked in readOnly
  checkForm.dispatchEvent({ type: "click", bubbles: true, target: checkForm, preventDefault() {}, stopPropagation() {} });
  assert.equal(checkForm.dataset.eoFormChecked, "false", "checkbox click must be blocked in readOnly");
  checkForm.dispatchEvent({ type: "dblclick", bubbles: true, target: checkForm, preventDefault() {}, stopPropagation() {} });
  assert.equal(byId(h, "doc-form-dialog").open, false, "form dblclick dialog must be blocked in readOnly");

  // Shape/chart dblclick blocked in readOnly
  shape.dispatchEvent({ type: "dblclick", bubbles: true, target: shape, preventDefault() {}, stopPropagation() {} });
  assert.equal(byId(h, "doc-shape-dialog").open, false, "shape dblclick dialog must be blocked in readOnly");
  chart.dispatchEvent({ type: "dblclick", bubbles: true, target: chart, preventDefault() {}, stopPropagation() {} });
  assert.equal(byId(h, "doc-chart-dialog").open, false, "chart dblclick dialog must be blocked in readOnly");

  // Image rotate/crop handle drag blocked in readOnly
  const rotHandle = h.document.createElement("span");
  rotHandle.dataset.rotateHandle = "";
  let dragged = false;
  wordImg.onHandleDown(h.document, rotHandle, { clientX: 10, clientY: 10, preventDefault() { dragged = true; }, stopPropagation() {} });
  assert.equal(dragged, false, "rotate handle drag must be blocked in readOnly");

  // Comments blocked in readOnly
  assert.equal(notesApi.openNewCommentDialog(), false, "openNewCommentDialog must be blocked in readOnly");
  assert.equal(notesApi.addComment("금지 메모").changed, false, "addComment must be blocked in readOnly");
  assert.equal(notesApi.deleteComment(commentCardId).changed, false, "deleteComment must be blocked in readOnly");

  // Selection pane mutation buttons disabled and rejected in readOnly
  await run(h, "doc-obj-select-pane");
  assert.equal(byId(h, "btn-doc-select-front").disabled, true, "select pane front button disabled in readOnly");
  assert.equal(byId(h, "btn-doc-select-back").disabled, true, "select pane back button disabled in readOnly");
  assert.equal(byId(h, "btn-doc-select-hide-all").disabled, true, "select pane hide-all button disabled in readOnly");
  assert.equal(byId(h, "btn-doc-select-show-all").disabled, true, "select pane show-all button disabled in readOnly");
  const selectRowBtns = byId(h, "doc-select-list").querySelectorAll("button");
  assert.equal(selectRowBtns[1].disabled, true, "row lock button disabled in readOnly");
  assert.equal(selectRowBtns[2].disabled, true, "row hide button disabled in readOnly");
  h.userClick(byId(h, "btn-doc-select-hide-all"));
  await flushAsyncTurns(4);
  assert.equal(img.dataset.eoObjHidden, undefined, "hide-all must not mutate hidden state in readOnly");
  byId(h, "doc-select-dialog").close();

  // Toolbar controls & table clicks blocked in readOnly
  const firstP = h.editor.firstChild;
  const selRange = h.document.createRange();
  selRange.setStart(firstP.firstChild, 0);
  selRange.setEnd(firstP.firstChild, 2);
  h.host.getSelection().removeAllRanges();
  h.host.getSelection().addRange(selRange);
  h.document.dispatchEvent({ type: "selectionchange" });
  const fontSel = byId(h, "doc-font-select");
  if (fontSel) {
    fontSel.value = "돋움";
    fontSel.dispatchEvent({ type: "change", bubbles: true });
    assert.equal(Array.from(firstP.querySelectorAll("span")).some((s) => s.style?.fontFamily === "돋움"), false, "font select blocked in readOnly");
  }
  const styleSel = byId(h, "doc-style-select");
  if (styleSel) {
    styleSel.value = "제목 1";
    styleSel.dispatchEvent({ type: "change", bubbles: true });
    assert.equal(h.editor.firstChild.tagName, "P", "style select blocked in readOnly");
  }
  await run(h, "para-bullet");
  assert.equal(h.editor.querySelector("ul"), null, "para-bullet blocked in readOnly");
  h.userClick(byId(h, "btn-align-center"));
  await flushAsyncTurns(4);
  assert.notEqual(firstP.style.textAlign, "center", "align-center blocked in readOnly");
  const rowsBefore = tbody.children.length;
  addRowBtn.dispatchEvent({ type: "click", bubbles: true, target: addRowBtn });
  assert.equal(tbody.children.length, rowsBefore, "table add-row click blocked in readOnly");
  mergeBtn.dispatchEvent({ type: "click", bubbles: true, target: mergeBtn });
  assert.equal(td1.colSpan || 1, 1, "table merge click blocked in readOnly");

  // find-doc replace blocked in readOnly
  const docRuns = h.host.__EASYOFFICE_DOC_RUNS_UI__;
  const findSrc = h.host.__EASYOFFICE_CREATE_DOC_FIND_SOURCE__({ root: h.editor, document: h.document, env: h.host, withUndo: docRuns.withUndo });
  const blocks = [];
  findSrc.sync({ setBlocks(b) { blocks.push(...b); }, updateBlock() {} });
  const hit = blocks.find((b) => b.text.includes("보호"));
  assert.ok(hit);
  const repRes = findSrc.replace([{ id: hit.id, edits: [{ start: 0, end: 2, replacement: "변경" }] }]);
  assert.equal(repRes.replaced, 0, "find-doc replace must be blocked in readOnly");
  assert.ok(h.editor.textContent.includes("보호"), "find-doc text must stay unchanged in readOnly");
  findSrc.dispose();

  // isUndoBlocked only blocks when active module is DOC (not SLIDE/PDF/BOARD/BASE)
  assert.equal(reviewPane.isUndoBlocked(h.document, { scope: "workspace" }), true, "DOC undo blocked in readOnly");
  byId(h, "app").dataset.module = "SLIDE";
  assert.equal(reviewPane.isUndoBlocked(h.document, { scope: "workspace" }), false, "SLIDE undo must NOT be blocked by DOC readOnly");
  byId(h, "app").dataset.module = "PDF";
  assert.equal(reviewPane.isUndoBlocked(h.document, { scope: "workspace" }), false, "PDF undo must NOT be blocked by DOC readOnly");
  byId(h, "app").dataset.module = "BOARD";
  assert.equal(reviewPane.isUndoBlocked(h.document, { scope: "workspace" }), false, "BOARD undo must NOT be blocked by DOC readOnly");
  byId(h, "app").dataset.module = "BASE";
  assert.equal(reviewPane.isUndoBlocked(h.document, { scope: "workspace" }), false, "BASE undo must NOT be blocked by DOC readOnly");
  byId(h, "app").dataset.module = "DOC";

  // End-to-end SLIDE undo while DOC is readOnly must undo SLIDE and keep DOC readOnly intact
  await h.host.__EASYOFFICE_ACTIVATE_MODULE__("SLIDE");
  await flushAsyncTurns(6);
  const slideTotal = () => Number(/\/\s*(\d+)/.exec(byId(h, "slide-meta-status")?.textContent || "")?.[1] || 0);
  const slidesBefore = slideTotal();
  assert.ok(slidesBefore >= 1, "initial slide count present");
  h.userClick(byId(h, "btn-add-slide"));
  await flushAsyncTurns(6);
  assert.equal(slideTotal(), slidesBefore + 1, "slide added while DOC is readOnly");
  await run(h, "studio-undo");
  await flushAsyncTurns(10);
  assert.equal(slideTotal(), slidesBefore, "SLIDE undo must succeed while DOC is readOnly");
  await h.host.__EASYOFFICE_ACTIVATE_MODULE__("DOC");
  await flushAsyncTurns(6);
  assert.equal(h.editor.dataset.eoProtection, "readOnly", "DOC readOnly protection must stay intact after SLIDE undo");

  // Re-bind live references after DOC tab restore
  const tb2 = h.editor.querySelector(".eo-textbox");
  const shapeText2 = h.editor.querySelector(".eo-doc-shape-text");
  const textForm2 = h.editor.querySelector('.eo-form-ctrl[data-eo-form="text"]');
  const checkForm2 = h.editor.querySelector('.eo-form-ctrl[data-eo-form="checkbox"]');
  const ins2 = h.editor.querySelector('ins[data-eo-rev-id="9"]');

  // Unlock readOnly -> descendants restored
  await run(h, "doc-restrict-editing");
  byId(h, "doc-restrict-pass").value = "pw1";
  h.userClick(byId(h, "btn-doc-restrict-stop"));
  await flushAsyncTurns(10);
  assert.equal(tb2.getAttribute("contenteditable"), "true", "textbox contenteditable restored after unlock");
  assert.equal(shapeText2.getAttribute("contenteditable"), "true", "shape text contenteditable restored after unlock");
  assert.equal(textForm2.getAttribute("contenteditable"), "true", "text form control restored after unlock");

  // 2) Forms mode: only text form control stays editable; checkbox click works; textbox/shape/comments/form-dblclick blocked
  await run(h, "doc-restrict-editing");
  byId(h, "doc-restrict-enable").checked = true;
  byId(h, "doc-restrict-edit").value = "forms";
  byId(h, "doc-restrict-pass").value = "";
  h.userClick(byId(h, "btn-doc-restrict-start"));
  await flushAsyncTurns(10);
  assert.equal(tb2.getAttribute("contenteditable"), "false", "textbox disabled in forms mode");
  assert.equal(shapeText2.getAttribute("contenteditable"), "false", "shape text disabled in forms mode");
  assert.equal(textForm2.getAttribute("contenteditable"), "true", "text form control remains editable in forms mode");
  checkForm2.dispatchEvent({ type: "click", bubbles: true, target: checkForm2, preventDefault() {}, stopPropagation() {} });
  assert.equal(checkForm2.dataset.eoFormChecked, "true", "checkbox fill click allowed in forms mode");
  assert.equal(notesApi.openNewCommentDialog(), false, "comments blocked in forms mode");
  assert.equal(notesApi.addComment("금지").changed, false, "addComment blocked in forms mode");

  // Unlock forms mode
  await run(h, "doc-restrict-editing");
  h.userClick(byId(h, "btn-doc-restrict-stop"));
  await flushAsyncTurns(10);

  // 3) Comments mode: comments allowed, descendants disabled
  await run(h, "doc-restrict-editing");
  byId(h, "doc-restrict-enable").checked = true;
  byId(h, "doc-restrict-edit").value = "comments";
  byId(h, "doc-restrict-pass").value = "";
  h.userClick(byId(h, "btn-doc-restrict-start"));
  await flushAsyncTurns(10);
  assert.equal(tb2.getAttribute("contenteditable"), "false", "textbox disabled in comments mode");
  assert.equal(textForm2.getAttribute("contenteditable"), "false", "text form disabled in comments mode");
  assert.equal(notesApi.addComment("허용 메모").changed, true, "addComment allowed in comments mode");
  await run(h, "doc-restrict-editing");
  h.userClick(byId(h, "btn-doc-restrict-stop"));
  await flushAsyncTurns(10);

  // 4) trackedChanges with password: review-accept/reject (resolveAtCaret) blocked AND Ctrl+Z undo preserves protection & password!
  // Create a pre-protection undo snapshot first
  docRuns.withUndo(() => {
    h.editor.firstChild.firstChild.data = "보호 전 수정";
    return { changed: true };
  });
  await run(h, "doc-restrict-editing");
  byId(h, "doc-restrict-enable").checked = true;
  byId(h, "doc-restrict-edit").value = "trackedChanges";
  byId(h, "doc-restrict-pass").value = "trackSecret";
  h.userClick(byId(h, "btn-doc-restrict-start"));
  await flushAsyncTurns(10);

  // Place caret inside <ins> and try review-accept / review-reject
  const revRange = h.document.createRange();
  revRange.setStart(ins2.firstChild, 1);
  revRange.setEnd(ins2.firstChild, 1);
  h.host.getSelection().removeAllRanges();
  h.host.getSelection().addRange(revRange);
  assert.equal(notesApi.run("review-accept").changed, false, "review-accept must be blocked in trackedChanges protection");
  assert.equal(notesApi.run("review-reject").changed, false, "review-reject must be blocked in trackedChanges protection");
  assert.ok(h.editor.querySelector('ins[data-eo-rev-id="9"]'), "revision must stay intact");

  // Run workspace undo (Ctrl+Z) -> must NOT remove trackedChanges protection or password hash!
  await run(h, "studio-undo");
  await flushAsyncTurns(10);
  assert.equal(h.editor.dataset.eoProtection, "trackedChanges", "undo must not clear trackedChanges protection");
  assert.equal(h.editor.dataset.eoTrackChanges, "true", "undo must keep track changes enabled under trackedChanges protection");
  const afterUndoMeta = h.host.__EASYOFFICE_SAVE_DOC_META__.wordMetaPayload(h.editor.dataset.eoWordMeta);
  assert.equal(afterUndoMeta.docProtection?.edit, "trackedChanges", "undo must preserve docProtection in eoWordMeta");
  assert.ok(afterUndoMeta.docProtection?.passwordHash, "undo must preserve passwordHash in eoWordMeta");

  // Wrong password still rejected after undo
  await run(h, "doc-restrict-editing");
  byId(h, "doc-restrict-pass").value = "wrongPass";
  h.userClick(byId(h, "btn-doc-restrict-stop"));
  await flushAsyncTurns(8);
  assert.equal(h.editor.dataset.eoProtection, "trackedChanges", "wrong password still refused after undo");

  // Redo after undo must also keep trackedChanges protection & password hash
  await run(h, "studio-redo");
  await flushAsyncTurns(10);
  assert.equal(h.editor.dataset.eoProtection, "trackedChanges", "redo must keep trackedChanges protection");
  assert.equal(h.editor.dataset.eoTrackChanges, "true", "redo must keep track changes enabled");

  // Unlock with correct password, then Undo/Redo must NOT re-apply protection
  await run(h, "doc-restrict-editing");
  byId(h, "doc-restrict-pass").value = "trackSecret";
  h.userClick(byId(h, "btn-doc-restrict-stop"));
  await flushAsyncTurns(10);
  assert.equal(h.editor.dataset.eoProtection, undefined, "unlocked with correct password");
  await run(h, "studio-undo");
  await flushAsyncTurns(10);
  assert.equal(h.editor.dataset.eoProtection, undefined, "undo after unlock must not re-lock document");
  await run(h, "studio-redo");
  await flushAsyncTurns(10);
  assert.equal(h.editor.dataset.eoProtection, undefined, "redo after unlock must not re-lock document");
});

test("Regression: restrict editing blocks checklist click, keydown Tab/sub-sup/task, ruler drag, table Tab row-add & col-resize, textbox resize, header/footer edit, track-changes beforeinput, image dblclick/insert, PII scrub, and document-review-track", async () => {
  const h = await createRunHarness([p("보호 문서 010-1234-5678")]);
  const reviewPane = h.host.__EASYOFFICE_DOC_REVIEW_PANE__;
  const notesApi = h.host.__EASYOFFICE_DOC_NOTES_API__;
  const formApi = h.host.__EASYOFFICE_DOC_FORM_CONTROLS__;
  const imgApi = h.host.__EASYOFFICE_DOC_IMAGE_API__;
  const pageFrame = h.host.__EASYOFFICE_DOC_PAGE_FRAME__;
  const tbFmt = h.host.__EASYOFFICE_DOC_TEXT_BOX_FORMAT__;
  const docRuns = h.host.__EASYOFFICE_DOC_RUNS_UI__;

  // Checklist item
  const ul = h.document.createElement("ul");
  ul.dataset.eoList = "task";
  const li = h.document.createElement("li");
  li.dataset.eoList = "task";
  li.dataset.eoChecked = "false";
  li.textContent = "할 일";
  ul.appendChild(li);
  h.editor.appendChild(ul);

  // Inline table (1x2)
  const tbl = h.document.createElement("table");
  tbl.className = "doc-inline-table";
  const tbody = h.document.createElement("tbody");
  const tr = h.document.createElement("tr");
  const td1 = h.document.createElement("td");
  td1.textContent = "C1";
  const td2 = h.document.createElement("td");
  td2.textContent = "C2";
  td1.getBoundingClientRect = () => ({ left: 0, right: 100, top: 0, bottom: 20, width: 100, height: 20 });
  td2.getBoundingClientRect = () => ({ left: 100, right: 200, top: 0, bottom: 20, width: 100, height: 20 });
  tr.appendChild(td1);
  tr.appendChild(td2);
  tbody.appendChild(tr);
  tbl.appendChild(tbody);
  h.editor.appendChild(tbl);

  // Textbox + empty-string contenteditable descendant + image + text form control
  const tb = h.document.createElement("div");
  tb.className = "eo-textbox";
  tb.setAttribute("contenteditable", "");
  tb.dataset.eoTbW = "952500";
  tb.dataset.eoTbH = "476250";
  tb.style.width = "100px";
  tb.style.height = "50px";
  tb.textContent = "상자";
  h.editor.appendChild(tb);

  const textForm = h.document.createElement("span");
  formApi.applyControlToElement(textForm, { kind: "text", name: "F1", value: "폼", defaultText: "폼" });
  h.editor.firstChild.appendChild(textForm);

  const img = addImage(h, "이미지1");

  // Open header edit BEFORE applying readOnly, AND enable track changes BEFORE applying readOnly
  notesApi.toggleTrackChanges(true);
  assert.equal(h.editor.dataset.eoTrackChanges, "true");
  assert.equal(pageFrame.open("header"), true, "header opens before restriction");
  assert.equal(pageFrame.isEditing(), "header");

  // Apply readOnly restriction -> must close header/footer edit and lock contenteditable=""
  await run(h, "doc-restrict-editing");
  byId(h, "doc-restrict-enable").checked = true;
  byId(h, "doc-restrict-edit").value = "readOnly";
  byId(h, "doc-restrict-pass").value = "";
  h.userClick(byId(h, "btn-doc-restrict-start"));
  await flushAsyncTurns(10);

  assert.equal(pageFrame.isEditing(), null, "applying readOnly must exit header/footer editing");
  assert.equal(h.editor.getAttribute("contenteditable"), "false", "editor must stay non-editable after exiting header/footer");
  assert.equal(tb.getAttribute("contenteditable"), "false", 'contenteditable="" descendant must be disabled in readOnly');
  assert.equal(pageFrame.open("header"), false, "opening header/footer must be blocked in readOnly");
  assert.equal(h.editor.getAttribute("contenteditable"), "false", "editor stays non-editable after blocked header open");

  // 1) Checklist click & Ctrl+Alt+Enter & Tab list-level / tab-insert blocked in readOnly
  li.dispatchEvent({ type: "click", bubbles: true, target: li, offsetX: 8, preventDefault() {} });
  assert.equal(li.dataset.eoChecked, "false", "checklist click must be blocked in readOnly");

  const liRange = h.document.createRange();
  liRange.setStart(li.firstChild, 0);
  liRange.setEnd(li.firstChild, 1);
  h.host.getSelection().removeAllRanges();
  h.host.getSelection().addRange(liRange);
  h.document.dispatchEvent({ type: "selectionchange" });
  h.editor.dispatchEvent({ type: "keydown", key: "Tab", target: li, preventDefault() {}, stopPropagation() {} });
  assert.equal(li.dataset.eoListLevel, undefined, "Tab list-indent must be blocked in readOnly");
  h.editor.dispatchEvent({ type: "keydown", key: "Enter", ctrlKey: true, altKey: true, target: li, preventDefault() {}, stopPropagation() {} });
  assert.equal(li.dataset.eoChecked, "false", "Ctrl+Alt+Enter task toggle must be blocked in readOnly");
  h.editor.dispatchEvent({ type: "keydown", key: "=", code: "Equal", ctrlKey: true, target: li, preventDefault() {}, stopPropagation() {} });
  assert.equal(li.querySelector("span"), null, "Ctrl+= subscript must be blocked in readOnly");

  // 2) Tab in last table cell must NOT add a row in readOnly
  const td2Range = h.document.createRange();
  td2Range.setStart(td2.firstChild, 0);
  td2Range.setEnd(td2.firstChild, 0);
  h.host.getSelection().removeAllRanges();
  h.host.getSelection().addRange(td2Range);
  h.document.dispatchEvent({ type: "selectionchange" });
  h.editor.dispatchEvent({ type: "keydown", key: "Tab", target: td2, preventDefault() {}, stopPropagation() {} });
  assert.equal(tbody.children.length, 1, "Tab in last table cell must not add a row in readOnly");

  // 3) Table column border drag blocked in readOnly
  h.editor.dispatchEvent({ type: "pointerdown", button: 0, clientX: 100, clientY: 10, target: td1, preventDefault() {}, stopPropagation() {} });
  h.document.dispatchEvent({ type: "pointermove", clientX: 150, clientY: 10 });
  h.document.dispatchEvent({ type: "pointerup", clientX: 150, clientY: 10 });
  assert.equal(tbl.querySelector("colgroup"), null, "table column resize drag must be blocked in readOnly");

  // 4) Textbox CSS resize commitSizes must revert and not persist in readOnly
  tb.style.width = "220px";
  tb.style.height = "120px";
  tbFmt.commitSizes(h.editor, docRuns);
  assert.equal(tb.dataset.eoTbW, "952500", "textbox width EMU must stay unchanged in readOnly");
  assert.equal(tb.style.width, "100px", "textbox CSS width must revert in readOnly");

  // 5) Track-changes beforeinput must NOT insert <ins> in readOnly
  const pRange = h.document.createRange();
  pRange.setStart(h.editor.firstChild.firstChild, 0);
  pRange.setEnd(h.editor.firstChild.firstChild, 0);
  h.host.getSelection().removeAllRanges();
  h.host.getSelection().addRange(pRange);
  h.document.dispatchEvent({ type: "selectionchange" });
  h.editor.dispatchEvent({ type: "beforeinput", inputType: "insertText", data: "우회글", target: h.editor.firstChild, preventDefault() {}, stopImmediatePropagation() {} });
  assert.equal(h.editor.querySelector("ins[data-eo-rev-id]"), null, "beforeinput must not record tracked insertion in readOnly");

  // 6) Image dblclick size dialog & insertImageBytes blocked in readOnly
  img.dispatchEvent({ type: "dblclick", bubbles: true, target: img });
  assert.equal(byId(h, "doc-image-size-dialog").open, false, "image dblclick must not open size dialog in readOnly");
  const insImgRes = imgApi.insertImageBytes(new Uint8Array([0x89, 0x50, 0x4e, 0x47]), "x.png");
  assert.equal(insImgRes.changed, false, "insertImageBytes must be blocked in readOnly");

  // 7) Ruler pin drag blocked in readOnly
  const leftPin = byId(h, "doc-ruler-left-pin");
  if (leftPin) {
    leftPin.dispatchEvent({ type: "pointerdown", clientX: 10, pointerId: 1, preventDefault() {} });
    leftPin.dispatchEvent({ type: "pointermove", clientX: 90, pointerId: 1 });
    leftPin.dispatchEvent({ type: "pointerup", clientX: 90, pointerId: 1 });
    assert.equal(h.editor.firstChild.style.paddingLeft || "", "", "ruler pin drag must be blocked in readOnly");
  }

  // 8) PII scrub blocked in readOnly
  const piiTextBefore = h.editor.firstChild.textContent;
  h.userClick(byId(h, "btn-scrub-pii"));
  await flushAsyncTurns(10);
  assert.equal(h.editor.firstChild.textContent, piiTextBefore, "PII scrub must not mutate readOnly document");

  // 9) Ribbon document-review-track (menu review-track) blocked cleanly in readOnly (no IPC summary overwrite)
  const fb = byId(h, "status-command-feedback");
  if (fb) fb.textContent = "";
  await run(h, "review-track");
  assert.equal(h.editor.dataset.eoTrackChanges, "true", "review-track must not toggle track changes off in readOnly");
  assert.equal(fb?.textContent, "편집 제한이 적용된 문서입니다");

  // 10) Switch to forms mode while trackChanges is ON: beforeinput inside textForm must NOT wrap with <ins>
  reviewPane.applyProtectionToEditor(h.document, h.editor, { edit: "forms", enforcement: true });
  const formRange = h.document.createRange();
  formRange.setStart(textForm.firstChild, 1);
  formRange.setEnd(textForm.firstChild, 1);
  h.host.getSelection().removeAllRanges();
  h.host.getSelection().addRange(formRange);
  h.document.dispatchEvent({ type: "selectionchange" });
  h.editor.dispatchEvent({ type: "beforeinput", inputType: "insertText", data: "X", target: textForm, preventDefault() {}, stopImmediatePropagation() {} });
  assert.equal(h.editor.querySelector("ins[data-eo-rev-id]"), null, "typing in text form control under forms protection must not trigger tracked <ins>");

  // 11) Cross-module undo of a DOC snapshot while DOC is readOnly must be blocked
  reviewPane.applyProtectionToEditor(h.document, h.editor, { edit: "readOnly", enforcement: true });
  byId(h, "app").dataset.module = "SLIDE";
  assert.equal(reviewPane.isUndoBlocked(h.document, { scope: "workspace", activeModule: "DOC" }, { DOC: { layoutStyle: { eoWordMeta: h.editor.dataset.eoWordMeta } } }), true, "DOC snapshot undo from SLIDE must be blocked while DOC is readOnly");
  assert.equal(reviewPane.isUndoBlocked(h.document, { scope: "workspace", activeModule: "SLIDE" }, { DOC: { layoutStyle: { eoWordMeta: h.editor.dataset.eoWordMeta } } }), false, "SLIDE snapshot undo from SLIDE must remain allowed while DOC is readOnly");
  byId(h, "app").dataset.module = "DOC";
});
