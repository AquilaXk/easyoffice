import assert from "node:assert/strict";
import { editorCall, openSampleWithPanel } from "./hwp.mjs";

// The Hangul editor's own menu row in a real WebKit (PD-396): it is the window's one menu bar outside macOS (the desktop shell
// has no native bar there) and in a browser, it names the official 한글 menus and keys, and it gives way when the frame URL says
// that the macOS desktop shell draws the native bar (`nativeMenu=1`).

const READY_MS = 40000;
const STUDIO_URL = "/hwp-studio/index.html";

async function connectedEditor(page) {
  await page.waitForSelector("#hwp-frame");
  await page.waitForFunction(() => document.querySelector(".hwp-host-status")?.hidden === true, undefined, { timeout: READY_MS });
  return page.frameLocator("#hwp-frame");
}

/** A menu item's text with the Mac modifier symbols turned back into names (WebKit on a Mac shows ⌘ and ⌥). */
const keyText = (text) => text.replaceAll("⌘", "Ctrl+").replaceAll("⌥", "Alt+").replaceAll("⇧", "Shift+");

export const hwpMenuSteps = [
  ["the editor's menu row is the window's menu bar outside the macOS desktop app, with the official menus and keys", async (page) => {
    const studio = await connectedEditor(page);
    assert.equal(await studio.locator("#menu-bar").isVisible(), true, "the editor's own menu row is shown");
    assert.deepEqual(await studio.locator("#menu-bar .menu-item > .menu-title").allTextContents(), ["파일", "편집", "보기", "입력", "서식", "쪽", "표", "보안", "검토", "도구", "도움말"]);
    assert.equal(await studio.locator('#menu-bar .menu-item[data-menu="security"] .md-item[data-cmd="file:set-password"]').count(), 1, "보안 ▸ 문서 암호 설정");
    const item = (cmd) => studio.locator(`#menu-bar .md-item[data-cmd="${cmd}"]`);
    const shortcut = async (cmd) => keyText((await item(cmd).locator(".md-shortcut").textContent()) ?? "");
    assert.equal(await shortcut("insert:symbols"), "Ctrl+F10", "문자표");
    assert.equal(await shortcut("insert:hyperlink"), "Ctrl+K,H", "하이퍼링크");
    assert.equal(await shortcut("insert:field"), "Ctrl+K,E", "필드 입력");
    assert.equal(await shortcut("table:insert-row-col"), "Alt+Insert", "줄/칸 추가하기");
    assert.equal(await shortcut("table:delete-row-col"), "Alt+Delete", "줄/칸 지우기");
    assert.equal((await item("view:zoom-dialog").locator(".md-label").textContent()).trim(), "화면 확대/축소");
    assert.equal((await item("table:insert-row-col").locator(".md-label").textContent()).trim(), "줄/칸 추가하기");
    assert.equal(await item("table:insert-row-above").count(), 0, "the six direct row and column items are the two dialogs now");
    assert.equal(await item("table:delete-col").count(), 0);
    const pageMenu = studio.locator('#menu-bar .menu-item[data-menu="page"]');
    assert.deepEqual(await pageMenu.locator(":scope > .menu-dropdown > .md-sub > .md-label").allTextContents(), ["머리말/꼬리말", "단"]);
    assert.deepEqual(await pageMenu.locator(":scope > .menu-dropdown > .md-sub > .md-sub-panel > .md-sub > .md-label").allTextContents(), ["머리말", "꼬리말"], "머리말 and 꼬리말 are inside the one official item");
    assert.equal(await studio.locator('#menu-bar .menu-item[data-menu="review"] .md-item[data-cmd="edit:document-history"]').count(), 1, "문서 이력 관리 is in 검토");
    const tool = studio.locator('#menu-bar .menu-item[data-menu="tool"] .menu-dropdown');
    assert.equal(await tool.locator('.md-item[data-shell-cmd="theme-dark"]').count(), 1, "the theme follows 환경 설정");
    assert.equal(await studio.locator('#menu-bar .menu-item[data-menu="view"] [data-shell-cmd^="theme-"]').count(), 0, "the theme is not in 보기");
  }],

  ["보안 ▸ 문서 암호 설정: the reference dialog sets a password in the editor, the protected bytes need it to read back, and the shell sees only a flag", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    const before = await editorCall(page, "getSaveProtection", {});
    assert.deepEqual(before, { passwordProtected: false, passwordSet: false });
    await assert.rejects(editorCall(page, "exportHwpProtected", {}), /암호가 설정되어 있지 않습니다/, "nothing is exported without a password");
    // The command opens the dialog and answers when it is closed, so it is started and not awaited.
    void editorCall(page, "automation.execute", { id: "file:set-password", allowDialog: true }).catch(() => {});
    await studio.locator("#hwp-save-password-input").fill("12345");
    await studio.locator("#hwp-save-password-confirmation").fill("different");
    await studio.locator(".dialog-btn-primary").last().click();
    assert.equal(await studio.locator("#hwp-save-password-input").count(), 1, "a confirmation that differs keeps the dialog open");
    await studio.locator("#hwp-save-password-confirmation").fill("12345");
    await studio.locator(".dialog-btn-primary").last().click();
    await page.waitForFunction(async () => (await window.__eoCall("getSaveProtection", {})).passwordSet === true, undefined, { timeout: 10000 });
    assert.deepEqual(await editorCall(page, "getSaveProtection", {}), { passwordProtected: false, passwordSet: true });
    // The bytes stay inside the page: only sizes and verdicts come back.
    const result = await page.evaluate(async () => {
      const bytes = new Uint8Array(await window.__eoCall("exportHwpProtected", {}));
      const plain = new Uint8Array(await window.__eoCall("exportHwp", {}));
      const verdict = await window.__eoCall("verifyProtectedBytes", { data: bytes.slice() });
      const withoutPassword = await window.__eoCall("verifyBytes", { data: bytes.slice() }).then(() => "read", () => "refused");
      const seen = JSON.stringify([await window.__eoCall("getSaveProtection", {}), verdict]);
      return {
        size: bytes.length, magic: [bytes[0], bytes[1]], verdict, withoutPassword,
        sameAsPlain: bytes.length === plain.length && bytes.every((value, index) => value === plain[index]),
        leaked: seen.includes("12345"),
      };
    });
    assert.ok(result.size > 100 && result.magic[0] === 0xd0 && result.magic[1] === 0xcf, "an HWP 5.0 container");
    assert.equal(result.verdict.ok, true);
    assert.ok(result.verdict.pageCount > 0);
    assert.equal(result.withoutPassword, "refused", "without the password the same bytes cannot be read");
    assert.equal(result.sameAsPlain, false);
    assert.equal(result.leaked, false, "the password appears nowhere in what the shell can read");
    // The password belongs to this document: a new one does not carry it.
    await editorCall(page, "createBlankDocument", { skipUnsavedGuard: true });
    assert.deepEqual(await editorCall(page, "getSaveProtection", {}), { passwordProtected: false, passwordSet: false });
    await assert.rejects(editorCall(page, "exportHwpProtected", {}), /암호가 설정되어 있지 않습니다/);
  }],

  ["보안 ▸ 문서 암호 변경 및 해제: the dialog has the official parts, a wrong current password keeps it open, 변경 writes with the new password and 해제 drops it (PD-461)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    const security = studio.locator('#menu-bar .menu-item[data-menu="security"]');
    assert.deepEqual((await security.locator(".md-item .md-label").allTextContents()).slice(0, 3), ["문서 암호 설정…", "문서 암호 변경 및 해제…", "배포용 문서 편집"]);
    assert.equal(await security.locator('.md-item[data-cmd="file:clear-password"]').count(), 0, "the one item replaces 문서 암호 해제");
    void editorCall(page, "automation.execute", { id: "file:set-password", allowDialog: true }).catch(() => {});
    await studio.locator("#hwp-save-password-input").fill("12345");
    await studio.locator("#hwp-save-password-confirmation").fill("12345");
    await studio.locator(".dialog-btn-primary").last().click();
    await page.waitForFunction(async () => (await window.__eoCall("getSaveProtection", {})).passwordSet === true, undefined, { timeout: 10000 });
    const dialog = studio.locator(".dialog-wrap").filter({ has: studio.locator(".dialog-title", { hasText: "문서 암호 변경 및 해제" }) });
    const field = (label) => dialog.locator(`input[aria-label="${label}"]`);
    const open = () => void editorCall(page, "automation.execute", { id: "file:change-password", allowDialog: true }).catch(() => {});
    open();
    await dialog.waitFor();
    assert.deepEqual(await dialog.locator('input[name="password-action"]').evaluateAll((radios) => radios.map((radio) => radio.parentElement.textContent.trim())), ["암호 변경", "암호 해제"]);
    assert.deepEqual(await dialog.locator('input[type="password"]').evaluateAll((inputs) => inputs.map((input) => input.getAttribute("aria-label"))), ["현재 암호", "새 암호", "암호 확인"]);
    assert.equal((await dialog.locator(".dialog-btn-primary").textContent()).trim(), "변경", "the official button of 암호 변경");
    await field("현재 암호").fill("wrong");
    await field("새 암호").fill("abcde");
    await field("암호 확인").fill("abcde");
    await dialog.locator(".dialog-btn-primary").click();
    assert.match(await dialog.locator('[role="alert"]').textContent(), /현재 암호가 맞지 않습니다/);
    await field("현재 암호").fill("12345");
    await field("새 암호").fill("abcd");
    await field("암호 확인").fill("abcd");
    await dialog.locator(".dialog-btn-primary").click();
    assert.match(await dialog.locator('[role="alert"]').textContent(), /5자 이상/);
    await field("새 암호").fill("abcde");
    await field("암호 확인").fill("abcde");
    await dialog.locator(".dialog-btn-primary").click();
    await dialog.waitFor({ state: "detached" });
    const verdict = await page.evaluate(async () => {
      const bytes = new Uint8Array(await window.__eoCall("exportHwpProtected", {}));
      const checked = await window.__eoCall("verifyProtectedBytes", { data: bytes.slice() });
      const seen = JSON.stringify([await window.__eoCall("getSaveProtection", {}), checked]);
      return { ok: checked.ok, leaked: ["12345", "abcde", "wrong"].some((secret) => seen.includes(secret)) };
    });
    assert.equal(verdict.ok, true, "the bytes open with the new password");
    assert.equal(verdict.leaked, false, "no password is in what the shell can read");
    open();
    await dialog.waitFor();
    await dialog.locator('input[name="password-action"]').nth(1).check();
    assert.equal((await dialog.locator(".dialog-btn-primary").textContent()).trim(), "해제", "the official button of 암호 해제");
    assert.equal(await field("새 암호").isDisabled(), true);
    await field("현재 암호").fill("abcde");
    await dialog.locator(".dialog-btn-primary").click();
    await dialog.waitFor({ state: "detached" });
    assert.deepEqual(await editorCall(page, "getSaveProtection", {}), { passwordProtected: false, passwordSet: false });
  }],

  ["쪽 ▸ 쪽 번호 매기기: the dialog has the ten positions, the formats, 줄표 and 시작 번호, and reads its state back from the engine (PD-403)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    const pageMenu = studio.locator('#menu-bar .menu-item[data-menu="page"]');
    assert.deepEqual(await pageMenu.locator(':scope > .menu-dropdown > .md-item > .md-label').filter({ hasText: /쪽 번호 매기기|구역 나누기/ }).allTextContents(), ["쪽 번호 매기기…", "구역 나누기"]);
    const open = () => void editorCall(page, "automation.execute", { id: "page:page-number", allowDialog: true }).catch(() => {});
    const dialog = studio.locator(".dialog-wrap").filter({ has: studio.locator(".dialog-title", { hasText: "쪽 번호 매기기" }) });
    open();
    await dialog.waitFor();
    const radios = dialog.locator('input[type="radio"][name="page-number-position"]');
    assert.equal(await radios.count(), 10, "the ten positions");
    assert.deepEqual(await dialog.locator(".dialog-section-title").allTextContents(), ["번호 위치"]);
    assert.deepEqual(await dialog.locator(".pn-group-title").allTextContents(), ["각 쪽", "홀짝수 쪽"]);
    assert.equal(await dialog.locator("select.dialog-select option").count(), 17, "the 17 number formats");
    const box = await radios.first().boundingBox();
    const second = await radios.nth(1).boundingBox();
    assert.ok(box && second && Math.abs(box.y - second.y) < 2 && second.x > box.x, "the positions sit in a grid row");
    // 바깥쪽 위 (7), 로마 대문자, 줄표, 시작 번호 3.
    await dialog.locator('input[type="radio"][value="7"]').check();
    await dialog.locator("select.dialog-select").selectOption("2", { force: true }).catch(async () => {
      await dialog.locator("select.dialog-select").evaluate((select) => { select.value = "2"; select.dispatchEvent(new Event("change", { bubbles: true })); });
    });
    await dialog.locator('label.dialog-checkbox input[type="checkbox"]').check();
    await dialog.locator('input.dialog-input[type="number"]').fill("3");
    await dialog.locator(".dialog-btn-primary").click();
    await dialog.waitFor({ state: "detached" });
    open();
    await dialog.waitFor();
    assert.equal(await dialog.locator('input[type="radio"][value="7"]').isChecked(), true, "the position is read back");
    assert.equal(await dialog.locator("select.dialog-select").evaluate((select) => select.value), "2");
    assert.equal(await dialog.locator('label.dialog-checkbox input[type="checkbox"]').isChecked(), true);
    assert.equal(await dialog.locator('input.dialog-input[type="number"]').inputValue(), "3");
    await dialog.locator(".dialog-btn").last().click();
    await dialog.waitFor({ state: "detached" });
    // The engine's own text on the first page: - III - at the top (the start number 3 in roman capitals).
    // The sample numbers its pages from its own 새 번호 (the engine draws that number); the shape is the dialog's: - I - at the top.
    const batch = await editorCall(page, "getPrintPages", { from: 0, count: 4 });
    const shaped = batch.pages.some((p) => /<text[^>]*>-<\/text>\s*<text[^>]*>I<\/text>\s*<text[^>]*>-<\/text>/.test(p.svg));
    assert.ok(shaped, "a page carries the number in roman capitals between two dashes");
  }],

  ["쪽 ▸ 구역 나누기 adds a section at the caret and one undo takes it back (PD-403)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    const sections = async () => Number(/\/\s*(\d+)/.exec(await studio.locator("#sb-section").textContent())?.[1] ?? 0);
    const before = await sections();
    const ran = await editorCall(page, "automation.execute", { id: "page:section-break" });
    await studio.locator("#sb-section").filter({ hasText: new RegExp(`/\\s*${before + 1}`) }).waitFor({ timeout: 10000 }).catch(async (err) => {
      throw new Error(`${err.message.split("\n")[0]} (execute answered ${JSON.stringify(ran)}, status "${await studio.locator("#sb-section").textContent()}")`);
    });
    assert.equal(await sections(), before + 1);
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    await studio.locator("#sb-section").filter({ hasText: new RegExp(`/\\s*${before}\\b`) }).waitFor({ timeout: 10000 });
  }],

  ["파일 ▸ 미리 보기 shows the editor's pages in the preview pane (PD-403)", async (page) => {
    await openSampleWithPanel(page);
    const pages = await editorCall(page, "pageCount", {});
    assert.ok(pages > 1, "the sample has several pages");
    await page.evaluate(() => window.__EASYOFFICE_PRINT_PREVIEW__.open());
    await page.waitForSelector("#print-preview-stage .print-preview-sheet");
    assert.equal(await page.locator("#print-preview-stage .print-preview-sheet").count(), pages, "one card per page");
    assert.equal(await page.locator("#print-preview-stage .print-preview-sheet > .eo-print-page > svg").count(), pages, "each card holds the page's SVG");
    // nosemgrep: detect-non-literal-regexp pages는 위에서 세어 온 쪽 수(숫자)이다
    assert.match(await page.locator("#pp-page-status").textContent(), new RegExp(`1 / ${pages} 쪽`));
    const sheet = await page.locator("#print-preview-stage .print-preview-sheet").first().boundingBox();
    const svg = await page.locator("#print-preview-stage .print-preview-sheet svg").first().boundingBox();
    assert.ok(sheet && svg && svg.width > 100 && Math.abs(svg.width - sheet.width) < 4, "the page fills its card");
    await page.evaluate(() => window.__EASYOFFICE_PRINT_PREVIEW__.close());
  }],

  ["보기 ▸ 문서 창 ▸ 가로 눈금자·세로 눈금자: the two check items hide and show their ruler and give the room back to the page (PD-447)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    const view = studio.locator('#menu-bar .menu-item[data-menu="view"]');
    const rulers = () => studio.locator("body").evaluate(() => {
      const box = (id) => document.getElementById(id).getBoundingClientRect().toJSON();
      const shown = (id) => getComputedStyle(document.getElementById(id)).display !== "none";
      return { h: shown("h-ruler"), v: shown("v-ruler"), corner: shown("ruler-corner"), hBox: box("h-ruler"), vBox: box("v-ruler"), page: box("scroll-container") };
    });
    const toggle = async (cmd) => {
      await view.locator(".menu-title").click();
      await view.locator(":scope > .menu-dropdown > .md-sub > .md-label", { hasText: "문서 창" }).hover();
      assert.deepEqual(await view.locator(`:scope .md-sub-panel .md-item[data-cmd="${cmd}"]`).count(), 1, "the item is in 문서 창");
      await view.locator(`.md-item[data-cmd="${cmd}"]`).click();
    };
    const item = (cmd) => view.locator(`.md-item[data-cmd="${cmd}"]`);
    assert.equal(await view.locator('.md-sub .md-sub-panel .md-item[data-cmd$="-ruler"]').count(), 2, "the two check items are in the 문서 창 submenu");
    const start = await rulers();
    assert.deepEqual([start.h, start.v, start.corner], [true, true, true], "both rulers are shown at the start");
    assert.equal(await item("view:h-ruler").getAttribute("aria-checked"), "true");
    await toggle("view:h-ruler");
    const noH = await rulers();
    assert.deepEqual([noH.h, noH.v, noH.corner], [false, true, false], "the horizontal ruler is gone");
    assert.ok(noH.page.top < start.page.top - 15 && noH.page.height > start.page.height + 15, "the page area took its row back");
    assert.equal(await item("view:h-ruler").getAttribute("aria-checked"), "false");
    assert.equal(await item("view:v-ruler").getAttribute("aria-checked"), "true", "the other check item is not touched");
    await toggle("view:v-ruler");
    const none = await rulers();
    assert.deepEqual([none.h, none.v], [false, false]);
    assert.ok(none.page.left < start.page.left - 15 && none.page.width > start.page.width + 15, "and its column");
    await toggle("view:h-ruler");
    await toggle("view:v-ruler");
    const back = await rulers();
    assert.deepEqual([back.h, back.v, back.corner], [true, true, true]);
    assert.ok(Math.abs(back.page.top - start.page.top) < 2 && Math.abs(back.page.left - start.page.left) < 2, "the layout is as it was");
    assert.ok(back.hBox.width > 100 && back.vBox.height > 100, "the rulers are drawn again at their size");
  }],

  ["입력 ▸ 날짜/시간 문자열·코드·형식: the string and the code write today at the caret, the 형식 dialog picks the country and the format, one undo takes each back (PD-447)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    const insert = studio.locator('#menu-bar .menu-item[data-menu="insert"]');
    assert.deepEqual(await insert.locator(":scope > .menu-dropdown > .md-sub > .md-label").filter({ hasText: "날짜/시간/파일 이름" }).allTextContents(), ["날짜/시간/파일 이름"]);
    assert.deepEqual(await insert.locator('.md-item[data-cmd^="insert:date-"] .md-label').allTextContents(), ["날짜/시간 문자열", "날짜/시간 코드", "날짜/시간 형식"]);
    const texts = async () => (await editorCall(page, "readParagraphRange", { startIndex: 0, count: 200 })).paragraphs.map((p) => p.text);
    const dateText = /\d{4}년 \d{1,2}월 \d{1,2}일 [월화수목금토일]요일/;
    const dated = (list) => list.filter((text) => dateText.test(text)).length;
    const before = await texts();
    assert.equal(dated(before), 0);
    await editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: 0, charOffset: 0, length: 0 } });
    await editorCall(page, "automation.execute", { id: "insert:date-string" });
    const withString = await texts();
    assert.equal(dated(withString), 1, "the string is in the paragraph at the caret");
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.deepEqual(await texts(), before, "one undo takes the string back");
    await editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: 0, charOffset: 0, length: 0 } });
    await editorCall(page, "automation.execute", { id: "insert:date-code" });
    const withCode = await texts();
    assert.equal(dated(withCode), 1, "the code shows today's date as text");
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.deepEqual(await texts(), before, "one undo takes the code back");
    // the dialog: 국가 선택 and 기본 형식, the two buttons
    const dialog = studio.locator(".dialog-wrap").filter({ has: studio.locator(".dialog-title", { hasText: "날짜/시간 형식" }) });
    await editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: 0, charOffset: 0, length: 0 } });
    void editorCall(page, "automation.execute", { id: "insert:date-format", allowDialog: true }).catch(() => {});
    await dialog.waitFor();
    assert.deepEqual(await dialog.locator("select.dialog-select option").allTextContents(), ["한국", "미국", "일본", "중국", "대만"]);
    assert.equal(await dialog.locator('input[type="radio"][name="date-time-format"]').count(), 15, "the Korean list is the 15 base formats of the official page (PD-461)");
    assert.match((await dialog.locator("label.nd-radio-label").first().textContent()).trim(), /^\d{4}년 \d{2}월 \d{2}일$/, "the first one: 0 filled day and month");
    assert.match((await dialog.locator("label.nd-radio-label").nth(6).textContent()).trim(), /^\d{2}-\d{2}-\d{2} \d{1,2}:\d{2} [AP]\.M$/, "the seventh: the P.M form");
    assert.deepEqual(await dialog.locator("button.dialog-btn").filter({ hasText: /날짜\/시간/ }).allTextContents(), ["날짜/시간 코드", "날짜/시간 문자열"]);
    await dialog.locator("select.dialog-select").selectOption("en");
    assert.equal(await dialog.locator('input[type="radio"][name="date-time-format"]').count(), 6, "the list follows the country");
    await dialog.locator('input[type="radio"][name="date-time-format"]').nth(2).check();
    const chosen = (await dialog.locator("label.nd-radio-label").nth(2).textContent()).trim();
    assert.match(chosen, /^[A-Z][a-z]+ \d{1,2}, \d{4}$/, `a US format: ${chosen}`);
    await dialog.locator("button.dialog-btn", { hasText: "날짜/시간 문자열" }).click();
    await dialog.waitFor({ state: "detached" });
    assert.equal((await texts()).filter((text) => text.includes(chosen)).length, 1, "the string is written in the chosen format");
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.deepEqual(await texts(), before);
  }],

  ["입력 ▸ 날짜/시간 in a header: the caret space of the header is not the body, so nothing is written into the body and the editor says so (PD-447)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    await editorCall(page, "createBlankDocument", { skipUnsavedGuard: true });
    await editorCall(page, "applyCopilotEdits", { steps: [{ kind: "append", texts: ["본문 한 줄"] }] });
    const texts = async () => (await editorCall(page, "readParagraphRange", { startIndex: 0, count: 20 })).paragraphs.map((p) => p.text);
    const before = await texts();
    await editorCall(page, "automation.execute", { id: "page:header-create" });
    for (const id of ["insert:date-string", "insert:date-code"]) {
      await editorCall(page, "automation.execute", { id });
      assert.match(await studio.locator("#rhwp-toast-container").textContent(), /머리말·꼬리말·각주 안에는 날짜\/시간을 넣을 수 없습니다/, `${id}: the editor says why`);
      assert.deepEqual(await texts(), before, `${id}: the body is as it was`);
    }
  }],

  ["도구 ▸ 정렬: the dialog has the official parts and 실행 puts the block's paragraphs in 가나다 order, one undo restores them (PD-447)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    await editorCall(page, "createBlankDocument", { skipUnsavedGuard: true });
    await editorCall(page, "applyCopilotEdits", { steps: [{ kind: "append", texts: ["다람쥐", "가지", "나비"] }] });
    const words = async () => (await editorCall(page, "readParagraphRange", { startIndex: 0, count: 20 })).paragraphs.map((p) => p.text).filter((text) => text !== "");
    assert.deepEqual(await words(), ["다람쥐", "가지", "나비"]);
    const all = await editorCall(page, "readParagraphRange", { startIndex: 0, count: 20 });
    const first = all.paragraphs.findIndex((p) => p.text === "다람쥐");
    await editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: first, charOffset: 0, length: 3 } });
    await page.keyboard.press("Home");
    await page.keyboard.press("Shift+ArrowDown");
    await page.keyboard.press("Shift+ArrowDown");
    // A block that ends at the start of a paragraph does not hold that paragraph, so the block runs to the end of the third one.
    await page.keyboard.press("Shift+End");
    const dialog = studio.locator(".dialog-wrap").filter({ has: studio.locator(".dialog-title", { hasText: /^정렬/ }) });
    void editorCall(page, "automation.execute", { id: "tool:sort", allowDialog: true }).catch(() => {});
    await dialog.waitFor();
    assert.deepEqual(await dialog.locator(".dialog-section-title").allTextContents(), ["정렬 기준", "필드 구분", "정렬 설정"]);
    assert.deepEqual(await dialog.locator(".dialog-label").filter({ hasText: /번째/ }).allTextContents(), ["첫 번째", "두 번째", "세 번째"]);
    assert.deepEqual(await dialog.locator('select[aria-label="첫 번째 형식"] option').allTextContents(), ["글자(가나다)", "코드"]);
    assert.deepEqual(await dialog.locator('input[name="sort-delimiter"]').evaluateAll((radios) => radios.map((radio) => radio.parentElement.textContent.trim())), ["빈칸", "탭", "쉼표", "기호"]);
    assert.deepEqual(await dialog.locator("label.dialog-checkbox").allTextContents(), ["뒤에서 앞으로 비교", "종성/중성/초성 순으로 비교"]);
    assert.equal((await dialog.locator(".dialog-btn-primary").textContent()).trim(), "실행", "the official button");
    await dialog.locator(".dialog-btn-primary").click();
    await dialog.waitFor({ state: "detached" });
    assert.deepEqual(await words(), ["가지", "나비", "다람쥐"]);
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.deepEqual(await words(), ["다람쥐", "가지", "나비"], "one undo is the order before");
  }],

  ["도구 ▸ 정렬 in a table: a cell block of one column is sorted, the other column stays, the 위치 is closed, one undo restores it (PD-447)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    await editorCall(page, "createBlankDocument", { skipUnsavedGuard: true });
    await editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: 0, charOffset: 0, length: 0 } });
    void editorCall(page, "automation.execute", { id: "table:create", allowDialog: true }).catch(() => {});
    await studio.locator('div[data-row="3"][data-col="1"]').click();
    // A click into the first cell of the new table (the editor takes typed text into a cell only after a real click), then Tab goes
    // through the cells in order. The table starts at the top of the page, 3.1 cm from its left edge.
    await page.waitForTimeout(500);
    await studio.locator("#scroll-container").click({ position: { x: 200, y: 136 } });
    // Letters, because the browser's key events carry them into the cell; the order of letters is the order of the code.
    const cells = ["b", "r1", "a", "r2", "d", "r3", "c", "r4"];
    for (const [index, text] of cells.entries()) {
      await page.keyboard.type(text);
      if (index < cells.length - 1) await page.keyboard.press("Tab");
    }
    const shown = async () => {
      const batch = await editorCall(page, "getPrintPages", { from: 0, count: 1 });
      return [...batch.pages[0].svg.matchAll(/<text[^>]*>([^<]*)<\/text>/g)].map((m) => m[1]).join("");
    };
    const typed = await shown();
    assert.ok(typed.includes("br1ar2dr3cr4"), `the table holds the cells in the order typed: ${typed.slice(0, 80)}`);
    // Shift+Tab goes back to the last cell of the first column; the first F5 selects that cell (arrows move it), the second F5 lets the
    // arrows stretch the block, and three ArrowUp take it to the top.
    await page.keyboard.press("Shift+Tab");
    await page.waitForTimeout(150);
    await page.keyboard.press("F5");
    await page.keyboard.press("F5");
    for (let step = 0; step < 3; step += 1) await page.keyboard.press("ArrowUp");
    const dialog = studio.locator(".dialog-wrap").filter({ has: studio.locator(".dialog-title", { hasText: /^정렬/ }) });
    void editorCall(page, "automation.execute", { id: "tool:sort", allowDialog: true }).catch(() => {});
    await dialog.waitFor();
    assert.equal(await dialog.locator('select[aria-label$="위치"]').evaluateAll((selects) => selects.every((select) => select.disabled)), true, "the 위치 cannot be set in a table");
    assert.equal(await dialog.locator('select[aria-label="두 번째 형식"]').isDisabled(), true, "only the first 정렬 기준 is open");
    assert.equal(await dialog.locator('input[name="sort-delimiter"]').evaluateAll((radios) => radios.every((radio) => radio.disabled)), true, "no 필드 구분 either");
    await dialog.locator(".dialog-btn-primary").click();
    await dialog.waitFor({ state: "detached" });
    assert.ok((await shown()).includes("ar1br2cr3dr4"), "the first column is in order and the second column did not move");
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.ok((await shown()).includes("br1ar2dr3cr4"), "one undo is the order before");
  }],

  ["서식 ▸ 개요 번호 모양: the dialog has the 시작 번호 방식, the 적용 범위 and the shapes, 설정 changes the shape of the outline paragraphs, one undo restores it (PD-447)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    await editorCall(page, "createBlankDocument", { skipUnsavedGuard: true });
    await editorCall(page, "applyCopilotEdits", { steps: [{ kind: "append", texts: ["첫째"] }] });
    const index = (await editorCall(page, "readParagraphRange", { startIndex: 0, count: 20 })).paragraphs.findIndex((p) => p.text === "첫째");
    await editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: index, charOffset: 0, length: 2 } });
    // The editor makes an outline paragraph with the style 개요 1 (it has no 개요 적용/해제 command).
    const styleId = await studio.locator("#style-name option").evaluateAll((options) => {
      const option = options.find((candidate) => candidate.textContent.trim() === "개요 1");
      return option ? Number(option.value) : null;
    });
    assert.notEqual(styleId, null, "the style list has 개요 1");
    await editorCall(page, "automation.execute", { id: "format:apply-style", params: { styleId } });
    const numbers = async () => {
      const batch = await editorCall(page, "getPrintPages", { from: 0, count: 1 });
      return [...batch.pages[0].svg.matchAll(/<text[^>]*>([^<]*)<\/text>/g)].map((m) => m[1]).join("");
    };
    assert.match(await numbers(), /1\.첫째/, "the outline paragraph shows the first shape's number");
    const dialog = studio.locator(".dialog-wrap").filter({ has: studio.locator(".dialog-title", { hasText: "개요 번호 모양" }) });
    void editorCall(page, "automation.execute", { id: "format:outline-shape", allowDialog: true }).catch(() => {});
    await dialog.waitFor();
    assert.deepEqual(await dialog.locator(".dialog-section-title").allTextContents(), ["시작 번호 방식", "적용 범위", "개요 번호 모양"]);
    assert.deepEqual(await dialog.locator('input[name="outline-start"]').evaluateAll((radios) => radios.map((radio) => radio.parentElement.textContent.trim())), ["앞 구역의 개요 번호에 이어", "새 번호로 시작"]);
    assert.deepEqual(await dialog.locator('input[name="outline-scope"]').evaluateAll((radios) => radios.map((radio) => radio.parentElement.textContent.trim())), ["새 구역으로", "문서 전체", "현재 구역"]);
    assert.equal(await dialog.locator('input[name="outline-scope"]:checked').evaluate((radio) => radio.value), "current-section");
    assert.equal(await dialog.locator('input[name="outline-shape"]').count(), 6);
    assert.equal(await dialog.locator('input.dialog-input[type="number"]').isDisabled(), true, "the start number is open only for 새 번호로 시작");
    assert.equal((await dialog.locator(".dialog-btn-primary").textContent()).trim(), "설정", "the official button");
    await dialog.locator('input[name="outline-shape"][value="circled"]').check();
    await dialog.locator(".dialog-btn-primary").click();
    await dialog.waitFor({ state: "detached" });
    assert.match(await numbers(), /①첫째/, "the outline paragraph shows the chosen shape");
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.match(await numbers(), /1\.첫째/, "one undo is the shape before");
  }],

  ["표 ▸ 표 나누기·표 붙이기 sit before 줄/칸 추가하기 with their official keys and are off outside a table (PD-447)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    const table = studio.locator('#menu-bar .menu-item[data-menu="table"] > .menu-dropdown');
    const cmds = await table.locator(":scope > .md-item").evaluateAll((nodes) => nodes.map((node) => node.dataset.cmd));
    const at = (cmd) => cmds.indexOf(cmd);
    assert.ok(at("table:split") >= 0 && at("table:split") < at("table:attach") && at("table:attach") < at("table:insert-row-col"), cmds.join(","));
    assert.equal((await table.locator('[data-cmd="table:split"] .md-label').textContent()).trim(), "표 나누기");
    assert.equal((await table.locator('[data-cmd="table:attach"] .md-label').textContent()).trim(), "표 붙이기");
    assert.equal(keyText(await table.locator('[data-cmd="table:split"] .md-shortcut').textContent()), "Ctrl+N,A");
    assert.equal(keyText(await table.locator('[data-cmd="table:attach"] .md-shortcut').textContent()), "Ctrl+N,Z");
    await editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: 0, charOffset: 0, length: 0 } });
    assert.equal((await editorCall(page, "automation.execute", { id: "table:split" }).catch((err) => ({ ok: false, error: String(err) }))).ok, false, "outside a table the command is not run");
  }],

  ["입력 ▸ 파일 이름 넣기: the dialog has the official parts and 넣기 puts the file name as a code, one undo takes it back; in a header it is refused (PD-452)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    await editorCall(page, "createBlankDocument", { skipUnsavedGuard: true });
    await editorCall(page, "applyCopilotEdits", { steps: [{ kind: "append", texts: ["본문 한 줄"] }] });
    const texts = async () => (await editorCall(page, "readParagraphRange", { startIndex: 0, count: 20 })).paragraphs.map((p) => p.text);
    const before = await texts();
    const index = before.indexOf("본문 한 줄");
    const jump = () => editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: index, charOffset: 0, length: 6 } });
    const dialog = studio.locator(".dialog-wrap").filter({ has: studio.locator(".dialog-title", { hasText: "파일 이름 넣기" }) });
    await jump();
    await page.keyboard.press("Home");
    void editorCall(page, "automation.execute", { id: "insert:file-name", allowDialog: true }).catch(() => {});
    await dialog.waitFor();
    assert.deepEqual(await dialog.locator('input[name="file-name-format"]').evaluateAll((radios) => radios.map((radio) => [radio.parentElement.textContent.trim(), radio.checked, radio.disabled])), [["파일 이름만", true, false], ["경로 포함", false, true]], "경로 포함 is shown and closed: the editor does not know the folder");
    assert.equal((await dialog.locator("label.dialog-checkbox").textContent()).trim(), "양식 모드에서 편집 가능");
    assert.equal((await dialog.locator(".dialog-btn-primary").textContent()).trim(), "넣기", "the official button");
    await dialog.locator(".dialog-btn-primary").click();
    await dialog.waitFor({ state: "detached" });
    const after = await texts();
    assert.match(after[index], /^.+\.hwp본문 한 줄$/, `the name of the file is at the caret: ${after[index]}`);
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.deepEqual(await texts(), before, "one undo takes the code back");
    await editorCall(page, "automation.execute", { id: "page:header-create" });
    void editorCall(page, "automation.execute", { id: "insert:file-name", allowDialog: true }).catch(() => {});
    await dialog.waitFor();
    await dialog.locator(".dialog-btn-primary").click();
    assert.match(await studio.locator("#rhwp-toast-container").textContent(), /머리말·꼬리말·각주 안에는 파일 이름을 넣을 수 없습니다/, "the editor says why");
    assert.deepEqual(await texts(), before, "the body is as it was");
  }],

  ["서식 ▸ 개요 적용/해제 (Ctrl+Insert): the number of the first level shows and goes, one undo each, by the menu command and by the key (PD-452)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    await editorCall(page, "createBlankDocument", { skipUnsavedGuard: true });
    await editorCall(page, "applyCopilotEdits", { steps: [{ kind: "append", texts: ["첫째"] }] });
    const index = (await editorCall(page, "readParagraphRange", { startIndex: 0, count: 20 })).paragraphs.findIndex((p) => p.text === "첫째");
    const jump = () => editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: index, charOffset: 0, length: 2 } });
    const shown = async () => {
      const batch = await editorCall(page, "getPrintPages", { from: 0, count: 1 });
      return [...batch.pages[0].svg.matchAll(/<text[^>]*>([^<]*)<\/text>/g)].map((m) => m[1]).join("");
    };
    const style = () => studio.locator("#style-name").evaluate((select) => select.selectedOptions[0]?.textContent.trim());
    assert.equal(await shown(), "첫째");
    await jump();
    assert.equal((await editorCall(page, "automation.execute", { id: "format:outline-toggle" })).ok, true);
    assert.match(await shown(), /1\.첫째/, "개요 적용: the number of the first level");
    assert.equal(await style(), "개요 1", "and the style is 개요 1");
    await editorCall(page, "automation.execute", { id: "format:outline-toggle" });
    assert.equal(await shown(), "첫째", "개요 해제: the number is gone");
    assert.equal(await style(), "바탕글", "and the style is 바탕글 again");
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.match(await shown(), /1\.첫째/, "one undo of the 해제 gives the outline back");
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.equal(await shown(), "첫째", "one undo of the 적용 takes it away");
    await jump();
    await page.keyboard.press("Control+Insert");
    assert.match(await shown(), /1\.첫째/, "Ctrl+Insert runs the same command");
    await page.keyboard.press("Control+Insert");
    assert.equal(await shown(), "첫째");
    const format = studio.locator('#menu-bar .menu-item[data-menu="format"]');
    assert.equal((await format.locator('.md-item[data-cmd="format:outline-toggle"] .md-label').textContent()).trim(), "개요 적용/해제");
  }],

  ["서식 ▸ 글머리표 적용/해제 (Shift+Ctrl+Delete): the default bullet shows and goes, one undo each, by the menu command and by the key; 글머리표 모양 stays (PD-461)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    await editorCall(page, "createBlankDocument", { skipUnsavedGuard: true });
    await editorCall(page, "applyCopilotEdits", { steps: [{ kind: "append", texts: ["첫째"] }] });
    const index = (await editorCall(page, "readParagraphRange", { startIndex: 0, count: 20 })).paragraphs.findIndex((p) => p.text === "첫째");
    const jump = () => editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: index, charOffset: 0, length: 2 } });
    const shown = async () => {
      const batch = await editorCall(page, "getPrintPages", { from: 0, count: 1 });
      return [...batch.pages[0].svg.matchAll(/<text[^>]*>([^<]*)<\/text>/g)].map((m) => m[1]).join("");
    };
    assert.equal(await shown(), "첫째");
    await jump();
    assert.equal((await editorCall(page, "automation.execute", { id: "format:toggle-bullet" })).ok, true);
    assert.ok((await shown()).includes("●"), "적용: the bullet is drawn");
    await editorCall(page, "automation.execute", { id: "format:toggle-bullet" });
    assert.equal(await shown(), "첫째", "해제: the bullet is gone");
    await jump();
    await page.keyboard.press("Control+Shift+Delete");
    assert.ok((await shown()).includes("●"), "Shift+Ctrl+Delete runs the same command");
    await page.keyboard.press("Control+Shift+Delete");
    assert.equal(await shown(), "첫째");
    const format = studio.locator('#menu-bar .menu-item[data-menu="format"]');
    assert.deepEqual(await format.locator('.md-item[data-cmd="format:toggle-bullet"] .md-label').allTextContents(), ["글머리표 적용/해제"]);
    assert.equal(keyText((await format.locator('.md-item[data-cmd="format:toggle-bullet"] .md-shortcut').textContent()) ?? ""), "Shift+Ctrl+Delete");
    assert.equal(await format.locator('.md-item[data-cmd="format:bullet-shape"]').count(), 1, "글머리표 모양 is still there");
  }],

  ["쪽 ▸ 다단 설정 나누기 (Ctrl+Alt+Enter): the command runs at the start of a paragraph and one undo takes it back; the key is no longer 다단 설정's (PD-461)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    await editorCall(page, "createBlankDocument", { skipUnsavedGuard: true });
    await editorCall(page, "applyCopilotEdits", { steps: [{ kind: "append", texts: ["가", "나"] }] });
    const index = (await editorCall(page, "readParagraphRange", { startIndex: 0, count: 20 })).paragraphs.findIndex((p) => p.text === "나");
    // The saved bytes are read back by the engine: a page count above zero means the file with the break opens.
    const savedPages = () => page.evaluate(async () => {
      const bytes = new Uint8Array(await window.__eoCall("exportHwp", {}));
      return window.__eoCall("verifyBytes", { data: bytes.slice() }).then((verdict) => verdict.pageCount, () => -1);
    });
    assert.ok((await savedPages()) > 0);
    await editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: index, charOffset: 0, length: 1 } });
    await page.keyboard.press("Home");
    assert.equal((await editorCall(page, "automation.execute", { id: "page:column-def-break" })).ok, true);
    assert.ok((await savedPages()) > 0, "the document with the break is a valid file");
    assert.equal((await editorCall(page, "automation.execute", { id: "edit:undo" })).ok, true, "one undo takes the break back");
    const pageMenu = studio.locator('#menu-bar .menu-item[data-menu="page"]');
    assert.deepEqual(await pageMenu.locator('.md-item[data-cmd="page:column-def-break"] .md-label').allTextContents(), ["다단 설정 나누기"]);
    assert.equal(keyText((await pageMenu.locator('.md-item[data-cmd="page:column-def-break"] .md-shortcut').textContent()) ?? ""), "Ctrl+Alt+Enter");
    assert.equal(await pageMenu.locator('.md-item[data-cmd="page:col-settings"] .md-shortcut').count(), 0, "다단 설정 has no key of its own");
  }],

  ["입력 ▸ 글자 겹치기: the dialog has the official parts and 넣기 puts the overlapped characters at the caret, one undo takes them back; in a header it is refused (PD-452)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    await editorCall(page, "createBlankDocument", { skipUnsavedGuard: true });
    await editorCall(page, "applyCopilotEdits", { steps: [{ kind: "append", texts: ["앞뒤"] }] });
    const index = (await editorCall(page, "readParagraphRange", { startIndex: 0, count: 20 })).paragraphs.findIndex((p) => p.text === "앞뒤");
    const shown = async () => {
      const batch = await editorCall(page, "getPrintPages", { from: 0, count: 1 });
      return [...batch.pages[0].svg.matchAll(/<text[^>]*>([^<]*)<\/text>/g)].map((m) => m[1]).join("");
    };
    const dialog = studio.locator(".dialog-wrap").filter({ has: studio.locator(".dialog-title", { hasText: "글자 겹치기" }) });
    const before = await shown();
    await editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: index, charOffset: 0, length: 2 } });
    await page.keyboard.press("End");
    void editorCall(page, "automation.execute", { id: "insert:char-overlap", allowDialog: true }).catch(() => {});
    await dialog.waitFor();
    assert.equal((await dialog.locator(".dialog-label").first().textContent()).trim(), "겹쳐 쓸 글자");
    assert.deepEqual(await dialog.locator('input[name="overlap-kind"]').evaluateAll((radios) => radios.map((radio) => radio.parentElement.textContent.trim())), ["글자끼리 겹치기", "원 문자", "반전된 원 문자", "사각형 문자", "반전된 사각형 문자", "기타 문자"]);
    assert.equal(await dialog.locator("label.dialog-checkbox").textContent().then((t) => t.trim()), "모양 안에 글자 겹치기");
    assert.deepEqual(await dialog.locator("select.dialog-select").nth(1).locator("option").allTextContents(), ["50%", "60%", "70%", "80%", "90%", "100%", "110%", "120%", "130%", "140%", "150%"], "the official 50% to 150% (PD-461)");
    assert.equal((await dialog.locator(".dialog-btn-primary").textContent()).trim(), "넣기", "the official button");
    const text = dialog.locator('input.dialog-input[type="text"]');
    await text.fill("1 2");
    assert.equal(await text.inputValue(), "12", "a blank is not taken");
    assert.equal(await text.evaluate((input) => input.maxLength), 9, "nine characters at most");
    await dialog.locator('input[name="overlap-kind"][value="2"]').check();
    await dialog.locator(".dialog-btn-primary").click();
    await dialog.waitFor({ state: "detached" });
    const after = await shown();
    assert.notEqual(after, before, "the page shows the overlapped characters");
    assert.ok(after.includes("1") && after.includes("2"), `the characters are on the page: ${after}`);
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.equal(await shown(), before, "one undo takes them back");
    await editorCall(page, "automation.execute", { id: "page:header-create" });
    void editorCall(page, "automation.execute", { id: "insert:char-overlap", allowDialog: true }).catch(() => {});
    await dialog.waitFor();
    await dialog.locator('input.dialog-input[type="text"]').fill("7");
    await dialog.locator(".dialog-btn-primary").click();
    assert.match(await studio.locator("#rhwp-toast-container").textContent(), /머리말·꼬리말·각주 안에는 글자 겹치기를 넣을 수 없습니다/, "the editor says why");
  }],

  ["편집 ▸ 글자 바꾸기: the three dialogs have the official options and 바꾸기 converts the block, one undo each; without a block the command says so (PD-452)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    await editorCall(page, "createBlankDocument", { skipUnsavedGuard: true });
    await editorCall(page, "applyCopilotEdits", { steps: [{ kind: "append", texts: ["hello World. ok 12 ひらがな"] }] });
    const texts = async () => (await editorCall(page, "readParagraphRange", { startIndex: 0, count: 20 })).paragraphs.map((p) => p.text);
    const index = (await texts()).findIndex((text) => text.startsWith("hello"));
    assert.ok(index >= 0, `the appended paragraph is there: ${JSON.stringify(await texts())}`);
    const original = (await texts())[index];
    assert.equal(original, "hello World. ok 12 ひらがな");
    const select = () => editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: index, charOffset: 0, length: [...original].length } });
    const edit = studio.locator('#menu-bar .menu-item[data-menu="edit"]');
    assert.deepEqual(await edit.locator(":scope > .menu-dropdown > .md-sub > .md-label").filter({ hasText: "글자 바꾸기" }).allTextContents(), ["글자 바꾸기"]);
    assert.deepEqual(await edit.locator('.md-item[data-cmd^="edit:change-"] .md-label').allTextContents(), ["대문자/소문자 바꾸기", "전각/반각 바꾸기", "일어 바꾸기"]);
    const dialogOf = (title) => studio.locator(".dialog-wrap").filter({ has: studio.locator(".dialog-title", { hasText: title }) });
    const labels = (dialog, name) => dialog.locator(`input[name="${name}"]`).evaluateAll((radios) => radios.map((radio) => radio.parentElement.textContent.trim()));
    const run = async (id, title) => {
      await select();
      void editorCall(page, "automation.execute", { id, allowDialog: true }).catch(() => {});
      const dialog = dialogOf(title);
      await dialog.waitFor();
      assert.equal((await dialog.locator(".dialog-btn-primary").textContent()).trim(), "바꾸기", "the official button");
      return dialog;
    };
    // 대문자/소문자 바꾸기
    let dialog = await run("edit:change-case", "대문자/소문자 바꾸기");
    assert.deepEqual(await labels(dialog, "change-case-mode"), ["모두 대문자로", "모두 소문자로", "대소문자 서로 바꿈", "단어 첫 글자만 대문자로", "문장 첫 글자를 대문자로", "문장 첫 글자만 대문자로"]);
    await dialog.locator(".dialog-btn-primary").click();
    await dialog.waitFor({ state: "detached" });
    assert.equal((await texts())[index], "HELLO WORLD. OK 12 ひらがな", "모두 대문자로: only the English letters");
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.equal((await texts())[index], original, "one undo gives the block back");
    // 전각/반각 바꾸기
    dialog = await run("edit:change-width", "전각/반각 바꾸기");
    assert.deepEqual(await labels(dialog, "change-width-direction"), ["모두 반각으로", "모두 전각으로"]);
    assert.deepEqual(await dialog.locator("label.dialog-checkbox").allTextContents(), ["숫자", "영문자", "기호", "(일어) 가타카나", "한글 자모"]);
    await dialog.locator('input[name="change-width-direction"][value="full"]').check();
    await dialog.locator(".dialog-btn-primary").click();
    await dialog.waitFor({ state: "detached" });
    assert.equal((await texts())[index], "ｈｅｌｌｏ Ｗｏｒｌｄ. ｏｋ １２ ひらがな", "모두 전각으로: the digits and the English letters (the blanks and the full stop are symbols, not checked)");
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.equal((await texts())[index], original);
    // 일어 바꾸기
    dialog = await run("edit:change-japanese", "일어 바꾸기");
    assert.deepEqual(await labels(dialog, "change-kana-direction"), ["히라가나를 가타카나로", "가타카나를 히라가나로"]);
    await dialog.locator(".dialog-btn-primary").click();
    await dialog.waitFor({ state: "detached" });
    assert.equal((await texts())[index], "hello World. ok 12 ヒラガナ");
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.equal((await texts())[index], original);
    // without a block the command says so and opens nothing
    await select();
    await page.keyboard.press("Home");
    await editorCall(page, "automation.execute", { id: "edit:change-case", allowDialog: true }).catch(() => {});
    assert.equal(await dialogOf("대문자/소문자 바꾸기").count(), 0, "no dialog without a block");
  }],

  ["편집 ▸ 글자 바꾸기 and 입력 ▸ 글자 겹치기 in a table cell: the cell's text is converted and the overlap goes into the cell, one undo each (PD-452)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    await editorCall(page, "createBlankDocument", { skipUnsavedGuard: true });
    await editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: 0, charOffset: 0, length: 0 } });
    void editorCall(page, "automation.execute", { id: "table:create", allowDialog: true }).catch(() => {});
    await studio.locator('div[data-row="0"][data-col="1"]').click();
    await page.waitForTimeout(500);
    await studio.locator("#scroll-container").click({ position: { x: 200, y: 136 } });
    await page.keyboard.type("abcde");
    const shown = async () => {
      const batch = await editorCall(page, "getPrintPages", { from: 0, count: 1 });
      return [...batch.pages[0].svg.matchAll(/<text[^>]*>([^<]*)<\/text>/g)].map((m) => m[1]).join("");
    };
    assert.equal(await shown(), "abcde", "the cell holds the text typed");
    await page.keyboard.press("Home");
    await page.keyboard.press("Shift+End");
    const dialogOf = (title) => studio.locator(".dialog-wrap").filter({ has: studio.locator(".dialog-title", { hasText: title }) });
    void editorCall(page, "automation.execute", { id: "edit:change-case", allowDialog: true }).catch(() => {});
    await dialogOf("대문자/소문자 바꾸기").waitFor();
    await dialogOf("대문자/소문자 바꾸기").locator(".dialog-btn-primary").click();
    await dialogOf("대문자/소문자 바꾸기").waitFor({ state: "detached" });
    assert.equal(await shown(), "ABCDE", "the text of the cell is in capitals");
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.equal(await shown(), "abcde", "one undo gives it back");
    // the overlap at the end of the cell text
    await page.keyboard.press("End");
    void editorCall(page, "automation.execute", { id: "insert:char-overlap", allowDialog: true }).catch(() => {});
    const overlap = dialogOf("글자 겹치기");
    await overlap.waitFor();
    await overlap.locator('input.dialog-input[type="text"]').fill("7");
    await overlap.locator('input[name="overlap-kind"][value="1"]').check();
    await overlap.locator(".dialog-btn-primary").click();
    await overlap.waitFor({ state: "detached" });
    const withOverlap = await shown();
    assert.ok(withOverlap.startsWith("abcde") && withOverlap.includes("7"), `the overlapped character is in the cell: ${withOverlap}`);
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.equal(await shown(), "abcde", "one undo takes it back");
  }],

  ["편집 ▸ 글자 바꾸기 over a footnote: the footnote stays between the same two letters, and so it does in the saved HWP (PD-452)", async (page) => {
    await openSampleWithPanel(page);
    const studio = page.frameLocator("#hwp-frame");
    await editorCall(page, "createBlankDocument", { skipUnsavedGuard: true });
    await editorCall(page, "applyCopilotEdits", { steps: [{ kind: "append", texts: ["abcdefgh"] }] });
    const index = (await editorCall(page, "readParagraphRange", { startIndex: 0, count: 20 })).paragraphs.findIndex((p) => p.text === "abcdefgh");
    assert.ok(index >= 0);
    const select = (length) => editorCall(page, "focusTarget", { target: { kind: "body_paragraph", section: 0, paragraph: index, charOffset: 0, length } });
    await select(8);
    await page.keyboard.press("Home");
    for (let i = 0; i < 4; i++) await page.keyboard.press("ArrowRight");
    await editorCall(page, "automation.execute", { id: "insert:footnote" });
    await editorCall(page, "automation.execute", { id: "insert:note-close" });
    const savedControls = async () => {
      const [{ default: fs }, { default: path }, { pathToFileURL, fileURLToPath }] = await Promise.all([import("node:fs"), import("node:path"), import("node:url")]);
      const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
      globalThis.measureTextWidth = (font, text) => text.length * 10;
      const engine = await import(pathToFileURL(path.join(repo, "vendor/rhwp-core/rhwp.js")).href);
      engine.initSync({ module: fs.readFileSync(path.join(repo, "vendor/rhwp-core/rhwp_bg.wasm")) });
      const bytes = new Uint8Array(await page.evaluate(async () => Array.from(new Uint8Array(await window.__eoCall("exportHwp", {})))));
      const doc = new engine.HwpDocument(bytes);
      try {
        const para = Array.from({ length: doc.getParagraphCount(0) }, (_, p) => p).find((p) => doc.getTextRange(0, p, 0, 20).toLowerCase() === "abcdefgh");
        return { text: doc.getTextRange(0, para, 0, 20), controls: JSON.parse(doc.getControlTextPositions(0, para)) };
      } finally {
        doc.free();
      }
    };
    const before = await savedControls();
    assert.equal(before.text, "abcdefgh");
    assert.ok(before.controls.includes(4), `the footnote is between d and e: ${JSON.stringify(before)}`);
    await select(8);
    void editorCall(page, "automation.execute", { id: "edit:change-case", allowDialog: true }).catch(() => {});
    const dialog = studio.locator(".dialog-wrap").filter({ has: studio.locator(".dialog-title", { hasText: "대문자/소문자 바꾸기" }) });
    await dialog.waitFor();
    await dialog.locator(".dialog-btn-primary").click();
    await dialog.waitFor({ state: "detached" });
    const after = await savedControls();
    assert.equal(after.text, "ABCDEFGH", "the letters are in capitals");
    assert.deepEqual(after.controls, before.controls, "the footnote is still between D and E");
    await editorCall(page, "automation.execute", { id: "edit:undo" });
    assert.deepEqual(await savedControls(), before, "one undo gives back the letters and the footnote");
  }],

  ["the editor hides its own menu row when the shell says the native menu bar is drawn (nativeMenu=1) and keeps the toolbar", async (page) => {
    await page.goto(`${page.url().split("/?")[0]}${STUDIO_URL}?nativeMenu=1`);
    await page.waitForSelector("#icon-toolbar");
    assert.equal(await page.locator("#menu-bar").isVisible(), false, "no second menu row");
    assert.equal(await page.locator("#icon-toolbar").isVisible(), true, "the toolbar stays");
    assert.equal(await page.evaluate(() => document.documentElement.dataset.nativeMenu), "true");
    await page.goto(`${page.url().split("/hwp-studio/")[0]}${STUDIO_URL}`);
    await page.waitForSelector("#icon-toolbar");
    assert.equal(await page.locator("#menu-bar").isVisible(), true, "without the flag the row is shown");
  }],
];
