import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";

// PDF 암호화 저장·복호화 UI 연동 (PD-425, PD-472):
// - PDF 창에서 파일 ▸ 암호로 암호화… 메뉴 노출 및 #office-password-dialog 동작
// - 암호화된 PDF 열기 시 암호 입력 → 재시도 → 복호화된 decryptedPdfBase64를 pdfEdit.open으로 전달

const byId = (h, id) => h.document.getElementById(id);

test("PDF module enables doc-encrypt menu, sets in-memory openPassword and sends it via pdfEdit.save", async () => {
  const h = await createWorkspaceHarness({ search: "?module=PDF&win=w-pd472-pdf" });
  await flushAsyncTurns(10);
  switchModule(h.document, "PDF");
  await flushAsyncTurns(6);

  const menuItem = h.document.querySelector('.md-item[data-studio-menu-cmd="doc-encrypt"]');
  assert.ok(menuItem, "doc-encrypt menu item exists");
  assert.ok(menuItem.dataset.kinds.split(/\s+/).includes("PDF"), "doc-encrypt includes PDF module");

  const pwdApi = h.host.__EASYOFFICE_OFFICE_PASSWORD__;
  assert.equal(pwdApi.openEncryptDialog({ document: h.document, module: "PDF" }), true);
  assert.equal(byId(h, "office-password-dialog").open, true);

  byId(h, "office-pwd-input").value = "PdfUiSecret#1";
  byId(h, "office-pwd-confirm").value = "PdfUiSecret#1";
  h.userClick(byId(h, "btn-office-pwd-ok"));
  await flushAsyncTurns(4);
  assert.equal(byId(h, "office-password-dialog").open, false);
  assert.equal(pwdApi.getForModule("PDF"), "PdfUiSecret#1");

  // Verify pdf-edit.js forwards openPassword to desktopBridge.pdfEdit.save.
  const calls = [];
  const pdfEdit = h.host.__EASYOFFICE_CREATE_PDF_EDIT__({
    document: h.document,
    desktopBridge: {
      isAvailable: () => true,
      pdfEdit: {
        open: async (name, b64) => {
          calls.push({ op: "open", name, b64 });
          return { pages: 1 };
        },
        apply: async () => ({ pages: 1 }),
        save: async (name, openPassword) => {
          calls.push({ op: "save", name, openPassword });
          return { status: "saved", name: "out.pdf", bytes: 1024, pages: 1, warnings: [] };
        },
      },
    },
    getPdfRotationDeg: () => 0,
  });

  await pdfEdit.open("sec.pdf", new Uint8Array([0x25, 0x50, 0x44, 0x46]), {
    decryptedPdfBase64: "JVBERi0xLjcK",
  });
  assert.equal(calls[0].op, "open");
  assert.equal(calls[0].b64, "JVBERi0xLjcK", "decryptedPdfBase64 is forwarded to pdf_edit_open");

  const saved = await pdfEdit.save("out.pdf");
  assert.equal(saved.cancelled, false);
  assert.equal(calls[1].op, "save");
  assert.equal(calls[1].openPassword, "PdfUiSecret#1", "PDF openPassword is forwarded to pdf_edit_save");

  pwdApi.clearForModule("PDF");
  assert.equal(pwdApi.getForModule("PDF"), "");
});
