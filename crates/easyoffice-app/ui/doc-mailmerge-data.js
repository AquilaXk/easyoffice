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

  function evalRuleCond(actual, op, expected) {
    const a = String(actual ?? "").trim();
    const b = String(expected ?? "").trim();
    if (op === "==") return a === b;
    if (op === "!=") return a !== b;
    if (op === "empty") return a === "";
    if (op === "notEmpty") return a !== "";
    if (op === "contains") return b !== "" && a.includes(b);
    return false;
  }

  function evalMailRules(text, record) {
    const map = record || {};
    let out = String(text || "");
    // {{GREETING:prefix|field|suffix|fallback}}
    out = out.replace(/\{\{GREETING:([^|}]*)\|([^|}]*)\|([^|}]*)\|([^}]*)\}\}/g, (_, pre, fld, suf, fallback) => {
      const val = String(map[String(fld || "").trim()] ?? "").trim();
      if (!val) return String(fallback || "");
      return [pre, val + suf].filter((s) => String(s || "").trim() !== "").join(" ");
    });
    // {{IF field|op|expected|trueText|falseText}}
    out = out.replace(/\{\{IF:([^|}]*)\|([^|}]*)\|([^|}]*)\|([^|}]*)\|([^}]*)\}\}/g, (_, fld, op, exp, tTxt, fTxt) => {
      const actual = map[String(fld || "").trim()] ?? "";
      return evalRuleCond(actual, String(op || "").trim(), exp) ? String(tTxt || "") : String(fTxt || "");
    });
    // {{SKIPIF:field|op|expected}} and {{NEXT}} leave no visible text after evaluation
    out = out.replace(/\{\{SKIPIF:[^}]*\}\}/g, "").replace(/\{\{NEXT\}\}/g, "");
    return out;
  }

  function shouldSkipRecord(docText, record) {
    const map = record || {};
    const re = /\{\{SKIPIF:([^|}]*)\|([^|}]*)\|([^}]*)\}\}/g;
    for (const m of String(docText || "").matchAll(re)) {
      const actual = map[String(m[1] || "").trim()] ?? "";
      if (evalRuleCond(actual, String(m[2] || "").trim(), m[3])) return true;
    }
    return false;
  }

  function formatRecordPreview(docText, record, replaceFn) {
    const sample = String(docText || "").trim().slice(0, 600);
    return replaceFn(evalMailRules(sample, record || {}), record || {});
  }

  function parseA1Ref(ref) {
    const m = /^([A-Za-z]{1,3})([1-9][0-9]*)$/.exec(String(ref || "").trim());
    if (!m) return null;
    let col = 0;
    const letters = m[1].toUpperCase();
    for (let i = 0; i < letters.length; i += 1) col = col * 26 + (letters.charCodeAt(i) - 64);
    const row = Number.parseInt(m[2], 10);
    if (!Number.isSafeInteger(row) || col < 1 || col > 16384 || row > 1048576) return null;
    return { col: col - 1, row };
  }

  function cellText(cell) {
    for (const key of ["display", "value", "raw"]) {
      const v = cell[key];
      if (v !== undefined && v !== null) {
        const s = String(v).trim();
        if (s !== "") return s;
      }
    }
    return "";
  }

  function extractSheetRows(sheet) {
    const cells = Array.isArray(sheet?.cells) ? sheet.cells : [];
    const rowMap = new Map();
    let maxCol = 0;
    let colOverflow = false;
    for (const cell of cells) {
      if (!cell || typeof cell !== "object") continue;
      const pos = parseA1Ref(cell.ref);
      if (!pos) continue;
      const val = cellText(cell);
      if (val === "") continue;
      if (pos.col >= MAX_COLS) {
        colOverflow = true;
        continue;
      }
      let arr = rowMap.get(pos.row);
      if (!arr) {
        arr = [];
        rowMap.set(pos.row, arr);
      }
      arr[pos.col] = val;
      if (pos.col + 1 > maxCol) maxCol = pos.col + 1;
    }
    const rowNums = Array.from(rowMap.keys()).sort((a, b) => a - b);
    return { rowMap, rowNums, maxCol, colOverflow };
  }

  function parseWorkbookSheets(sheets, requestedSheet) {
    if (!Array.isArray(sheets) || sheets.length === 0) return { error: "워크북에 시트가 없습니다." };
    const sheetNames = sheets.map((s, idx) => String(s?.name || ("Sheet" + (idx + 1))));
    let idx = 0;
    if (requestedSheet) {
      const found = sheetNames.indexOf(String(requestedSheet));
      if (found < 0) return { error: "선택한 시트를 찾을 수 없습니다.", sheetNames, activeSheet: sheetNames[0] };
      idx = found;
    }
    let parsed = extractSheetRows(sheets[idx]);
    if (!requestedSheet && parsed.rowNums.length < 2 && sheets.length > 1) {
      for (let i = 1; i < sheets.length; i += 1) {
        const cand = extractSheetRows(sheets[i]);
        if (cand.rowNums.length >= 2) {
          idx = i;
          parsed = cand;
          break;
        }
      }
    }
    const { rowMap, rowNums, maxCol, colOverflow } = parsed;
    if (colOverflow) {
      return { error: "열 수가 상한(" + MAX_COLS + "열)을 초과했습니다.", sheetNames, activeSheet: sheetNames[idx] };
    }
    if (rowNums.length < 2) {
      return { error: "머리글 행과 1건 이상의 데이터 행이 필요합니다.", sheetNames, activeSheet: sheetNames[idx] };
    }
    if (rowNums.length - 1 > MAX_RECORDS) {
      return { error: "레코드 수가 상한(" + MAX_RECORDS + "건)을 초과했습니다.", sheetNames, activeSheet: sheetNames[idx] };
    }
    const hdrRow = rowMap.get(rowNums[0]) || [];
    const colCount = Math.min(MAX_COLS, Math.max(maxCol, hdrRow.length));
    const fields = [];
    for (let c = 0; c < colCount; c += 1) fields.push(String(hdrRow[c] || "").trim() || ("열" + (c + 1)));
    const records = rowNums.slice(1).map((rNum) => {
      const src = rowMap.get(rNum) || [];
      const rec = Object.create(null);
      for (let c = 0; c < fields.length; c += 1) rec[fields[c]] = src[c] ?? "";
      return rec;
    });
    return { fields, records, sheetNames, activeSheet: sheetNames[idx] };
  }

  async function decodeXlsxForMailMerge(bytes, fileName, invoke, b64Fn, btoaFn) {
    const data = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes || []);
    if (data.length === 0) return { error: "데이터 원본이 비어 있습니다." };
    if (data.length > MAX_SOURCE_BYTES) return { error: "데이터 원본 크기가 2 MiB 한도를 초과했습니다." };
    if (typeof invoke !== "function" || typeof b64Fn !== "function") {
      return { error: "통합 문서 디코더를 사용할 수 없습니다." };
    }
    try {
      const sourceBase64 = b64Fn(data, btoaFn);
      const req = {
        action: "decode",
        fileName: String(fileName || "recipients.xlsx"),
        sourceBase64,
        maxRows: MAX_RECORDS + 2,
        maxCols: MAX_COLS,
        strictGridLimits: true,
      };
      const res = await invoke("convert_document_format", JSON.stringify(req));
      if (res?.status !== "OK" || res?.module !== "SHEET" || !Array.isArray(res.sheets)) {
        return { error: res?.error || "통합 문서를 읽지 못했습니다." };
      }
      const truncated = Array.isArray(res.warnings)
        && res.warnings.some((w) => /편집기 격자.*가져오지 않았습니다/.test(String(w)));
      if (truncated) {
        return { error: "데이터 원본이 허용 한도(" + MAX_RECORDS + "건 / " + MAX_COLS + "열)를 초과했습니다." };
      }
      return { sheets: res.sheets };
    } catch (err) {
      return { error: "통합 문서를 읽지 못했습니다" + (err?.message ? ": " + err.message : ".") };
    }
  }

  host.__EASYOFFICE_DOC_MAILMERGE_DATA__ = {
    MAX_SOURCE_BYTES,
    MAX_RECORDS,
    MAX_COLS,
    MAX_BATCH_MERGE_RECORDS,
    parseDataSourceText,
    parseWorkbookSheets,
    decodeXlsxForMailMerge,
    parseA1Ref,
    evalMailRules,
    shouldSkipRecord,
    formatRecordPreview,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
