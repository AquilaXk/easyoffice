(function (host) {
  "use strict";

  // Bounded RFC-4180 CSV/TSV & JSON data-source parser + batch-merge helper for DOC mail merge (`PD-426`).
  const MAX_SOURCE_BYTES = 2 * 1024 * 1024;
  const MAX_RECORDS = 500;
  const MAX_COLS = 64;
  const MAX_BATCH_MERGE_RECORDS = 100;

  function parseDelimited(text, delim) {
    const rows = [];
    let row = [];
    let cell = "";
    let inQuotes = false;
    for (let i = 0; i < text.length; i += 1) {
      const ch = text[i];
      if (inQuotes) {
        if (ch === '"' && text[i + 1] === '"') {
          cell += '"';
          i += 1;
        } else if (ch === '"') {
          inQuotes = false;
        } else {
          cell += ch;
        }
      } else if (ch === '"') {
        inQuotes = true;
      } else if (ch === delim) {
        if (row.length < MAX_COLS) row.push(cell.trim());
        cell = "";
      } else if (ch === "\r" || ch === "\n") {
        if (ch === "\r" && text[i + 1] === "\n") i += 1;
        if (row.length < MAX_COLS) row.push(cell.trim());
        if (row.some((v) => v !== "")) rows.push(row);
        row = [];
        cell = "";
        if (rows.length > MAX_RECORDS + 1) break;
      } else {
        cell += ch;
      }
    }
    if (cell !== "" || row.length > 0) {
      if (row.length < MAX_COLS) row.push(cell.trim());
      if (row.some((v) => v !== "")) rows.push(row);
    }
    return rows;
  }

  function utf8BytesExceed(text, limit) {
    if (text.length > limit) return true;
    if (text.length * 3 <= limit) return false;
    let bytes = 0;
    for (let i = 0; i < text.length; i += 1) {
      const c = text.charCodeAt(i);
      if (c < 0x80) bytes += 1;
      else if (c < 0x800) bytes += 2;
      else if (c >= 0xd800 && c <= 0xdbff && i + 1 < text.length) {
        const next = text.charCodeAt(i + 1);
        if (next >= 0xdc00 && next <= 0xdfff) {
          bytes += 4;
          i += 1;
        } else {
          bytes += 3;
        }
      } else {
        bytes += 3;
      }
      if (bytes > limit) return true;
    }
    return false;
  }

  function parseDataSourceText(rawText, fileName) {
    const text = String(rawText ?? "").replace(/^\uFEFF/, "");
    if (!text.trim()) return { error: "데이터 원본이 비어 있습니다." };
    if (utf8BytesExceed(text, MAX_SOURCE_BYTES)) return { error: "데이터 원본 크기가 2 MiB 한도를 초과했습니다." };
    const lower = String(fileName || "").toLowerCase();
    if (lower.endsWith(".json") || text.trim().startsWith("[")) {
      try {
        const parsed = JSON.parse(text);
        if (!Array.isArray(parsed) || parsed.length === 0) return { error: "JSON 배열 레코드가 비어 있습니다." };
        if (parsed.length > MAX_RECORDS) return { error: "레코드 수가 상한(" + MAX_RECORDS + "건)을 초과했습니다." };
        const fieldSet = new Set();
        const records = [];
        for (const item of parsed) {
          if (!item || typeof item !== "object" || Array.isArray(item)) continue;
          const rec = Object.create(null);
          for (const k of Object.keys(item).slice(0, MAX_COLS)) {
            const key = String(k).trim();
            if (!key) continue;
            fieldSet.add(key);
            rec[key] = item[k] === null || item[k] === undefined ? "" : String(item[k]);
          }
          if (Object.keys(rec).length > 0) records.push(rec);
        }
        return records.length > 0 ? { fields: [...fieldSet], records } : { error: "유효한 레코드가 없습니다." };
      } catch {
        return { error: "JSON 형식이 올바르지 않습니다." };
      }
    }
    const firstLine = text.split(/\r?\n/, 1)[0] || "";
    const delim = lower.endsWith(".tsv") || (firstLine.includes("\t") && !firstLine.includes(",")) ? "\t" : ",";
    const rows = parseDelimited(text, delim);
    if (rows.length < 2) return { error: "머리글 행과 1건 이상의 데이터 행이 필요합니다." };
    if (rows.length - 1 > MAX_RECORDS) return { error: "레코드 수가 상한(" + MAX_RECORDS + "건)을 초과했습니다." };
    const fields = rows[0].map((h, i) => h || "열" + (i + 1));
    const records = rows.slice(1).map((r) => {
      const rec = Object.create(null);
      for (let i = 0; i < fields.length; i += 1) rec[fields[i]] = r[i] ?? "";
      return rec;
    });
    return { fields, records };
  }

  function formatRecordPreview(docText, record, replaceFn) {
    const sample = String(docText || "").trim().slice(0, 600);
    return replaceFn(sample, record || {});
  }

  host.__EASYOFFICE_DOC_MAILMERGE_DATA__ = {
    MAX_SOURCE_BYTES,
    MAX_RECORDS,
    MAX_COLS,
    MAX_BATCH_MERGE_RECORDS,
    parseDataSourceText,
    formatRecordPreview,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
