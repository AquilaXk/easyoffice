// EasyOffice fork of rhwp-studio/src/core/pdf-open.ts (rhwp 0.9, MIT): the embed profile does not import PDF files.
// The upstream module starts a worker that loads a second copy of the WASM (rhwp-shared/pdf/import-worker.js), which
// the bundle must not carry (one .wasm file, built without the PDF import features). The bridge still imports this
// module, so the names stay and every call that would import a PDF fails with the code the editor already knows.

export interface PdfImportPolicy { backend: { inputBytes: number }; [key: string]: unknown }

export interface PdfInputSource {
  byteLength: number;
  read(): Promise<Uint8Array>;
}

export interface PreparedPdfDocument {
  input: Uint8Array;
  editable: Uint8Array;
  diagnostics: Record<string, unknown>;
  pageCount: number;
  deadline: number;
  reopen: Readonly<{ inputBytes: number; decodedBytes: number; options: string }>;
}

const DISABLED = 'PDF_IMPORT_DISABLED: 이 빌드에서는 PDF 가져오기를 사용할 수 없습니다.';

export function isPdfInput(data: Uint8Array, fileName: string): boolean {
  return /\.pdf$/i.test(fileName)
    || new TextDecoder('ascii').decode(data.subarray(0, 1024)).includes('%PDF-');
}

export async function preparePdfForEditor(): Promise<PreparedPdfDocument> {
  throw new Error(DISABLED);
}

export async function publishPreparedPdf(): Promise<void> {
  throw new Error(DISABLED);
}
