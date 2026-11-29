// EasyOffice BASE 다중 범위 클립보드(복사·잘라내기·추가 붙여넣기·연속 채우기 계획기) (PD-294, PD-316).

(function (host) {
  "use strict";

  const MAX_MULTI_RANGES = 64, MAX_FILL_EXTEND_DIGITS = 15, MS_PER_DAY = 86400000;
  const ISO_DATE_RX = /^(\d{4})-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])$/;
  const SUFFIX_NUM_RX = /^([\s\S]*?)(\d+)$/;
  const DAYS_KO = ["일", "월", "화", "수", "목", "금", "토"];
  const CYCLE_TABLES = [
    DAYS_KO, DAYS_KO.map((d) => d + "요일"), Array.from({ length: 12 }, (_, i) => i + 1 + "월"),
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
  ];

  const cloneValue = (v) => (Array.isArray(v) ? v.slice() : v);
  const ascNum = (a, b) => a - b;
  const parseFieldInput = (field, raw, relationIds) => (field.type === "relation" && typeof raw === "string" ? relationIds(field, raw) : raw);

  function parseIsoDateUtcMs(raw) {
    const m = ISO_DATE_RX.exec(String(raw || "").trim());
    if (!m) return null;
    const y = Number(m[1]), mo = Number(m[2]), d = Number(m[3]);
    const ms = Date.UTC(y, mo - 1, d);
    const dt = new Date(ms);
    return dt.getUTCFullYear() === y && dt.getUTCMonth() === mo - 1 && dt.getUTCDate() === d ? ms : null;
  }

  function formatIsoDateUtc(ms) {
    const dt = new Date(ms), p2 = (n) => String(n).padStart(2, "0");
    return `${dt.getUTCFullYear()}-${p2(dt.getUTCMonth() + 1)}-${p2(dt.getUTCDate())}`;
  }

  function serializeRanges(ranges, win, fields, toTsv) {
    if (!ranges || ranges.length === 0) return { ok: true, text: "" };
    if (ranges.length === 1) {
      const box = ranges[0], out = [];
      for (let r = box.r1; r <= box.r2; r += 1) {
        const rec = win.recordAt(r - 1);
        if (rec) out.push(fields.slice(box.c1 - 1, box.c2).map((f) => rec.displays[f.id]));
      }
      return { ok: true, text: toTsv(out) };
    }
    const head = ranges[0];
    if (ranges.every((rg) => rg.c1 === head.c1 && rg.c2 === head.c2)) {
      const uniqRows = new Set();
      for (const rg of ranges) for (let r = rg.r1; r <= rg.r2; r += 1) if (win.recordAt(r - 1)) uniqRows.add(r);
      const out = Array.from(uniqRows).sort(ascNum).map((r) => {
        const rec = win.recordAt(r - 1);
        return fields.slice(head.c1 - 1, head.c2).map((f) => rec.displays[f.id]);
      });
      return { ok: true, text: toTsv(out) };
    }
    if (ranges.every((rg) => rg.r1 === head.r1 && rg.r2 === head.r2)) {
      const uniqCols = new Set();
      for (const rg of ranges) for (let c = rg.c1; c <= rg.c2; c += 1) uniqCols.add(c);
      const cols = Array.from(uniqCols).sort(ascNum), out = [];
      for (let r = head.r1; r <= head.r2; r += 1) {
        const rec = win.recordAt(r - 1);
        if (rec) out.push(cols.map((c) => rec.displays[fields[c - 1].id]));
      }
      return { ok: true, text: toTsv(out) };
    }
    return { ok: false, error: "다중 선택 영역의 행 또는 열 범위가 서로 달라 복사할 수 없습니다." };
  }

  function clearEditsOf(ranges, win, fields, emptyValueOf) {
    const edits = [], seen = new Set();
    for (const box of ranges) {
      for (let r = box.r1; r <= box.r2; r += 1) {
        const rec = win.recordAt(r - 1);
        if (!rec) continue;
        for (let c = box.c1; c <= box.c2; c += 1) {
          const fld = fields[c - 1];
          if (!fld || fld.type === "formula") continue;
          const k = rec.record.id + "\0" + fld.id;
          if (!seen.has(k)) { seen.add(k); edits.push({ recordId: rec.record.id, fieldId: fld.id, value: emptyValueOf(fld) }); }
        }
      }
    }
    return edits;
  }

  function planPaste(rows, ranges, win, fields, relationIds, appendOnly = false) {
    const tail = ranges?.[ranges.length - 1] || { r1: 1, c1: 1, r2: 1, c2: 1 };
    const broadcastSingle = !appendOnly && rows.length === 1 && rows[0].length === 1 && ((ranges?.length || 0) > 1 || tail.r1 !== tail.r2 || tail.c1 !== tail.c2);
    const edits = [], newRows = [], seen = new Set();
    if (broadcastSingle) {
      const scalar = rows[0][0];
      for (const box of ranges) {
        for (let r = box.r1; r <= box.r2; r += 1) {
          const rec = win.recordAt(r - 1);
          if (!rec) continue;
          for (let c = box.c1; c <= box.c2; c += 1) {
            const fld = fields[c - 1], k = rec.record.id + "\0" + fld.id;
            if (!fld || fld.type === "formula" || seen.has(k)) continue;
            seen.add(k);
            edits.push({ recordId: rec.record.id, fieldId: fld.id, value: parseFieldInput(fld, scalar, relationIds) });
          }
        }
      }
      return { edits, newRows, startC: tail.c1, endExistingR: tail.r2, endC: tail.c2, singleFill: true };
    }
    const startC = appendOnly ? 1 : tail.c1, count = win.count, cols = fields.length;
    let r = appendOnly ? count + 1 : tail.r1, endExistingR = 0, endC = startC;
    for (const line of rows) {
      while (r <= count && win.isGroup(r - 1)) r += 1;
      const take = Math.min(line.length, cols - startC + 1);
      if (take > 0) endC = Math.max(endC, startC + take - 1);
      if (r <= count) {
        const rec = win.recordAt(r - 1);
        for (let j = 0; j < take; j += 1) {
          const fld = fields[startC + j - 1];
          if (rec && fld && fld.type !== "formula") edits.push({ recordId: rec.record.id, fieldId: fld.id, value: parseFieldInput(fld, line[j], relationIds) });
        }
        endExistingR = r; r += 1;
      } else {
        const rowValues = {};
        for (let j = 0; j < take; j += 1) {
          const fld = fields[startC + j - 1];
          if (fld && fld.type !== "formula") rowValues[fld.id] = parseFieldInput(fld, line[j], relationIds);
        }
        newRows.push(rowValues);
      }
    }
    return { edits, newRows, startC, endExistingR, endC, singleFill: false };
  }

  function applyPasteMutation(M, state, tbl, edits, newRows, indexOpt) {
    if (newRows.length > 0 && tbl.records.length + newRows.length > M.MAX_RECORDS_PER_TABLE) {
      return { ok: false, error: `테이블당 최대 레코드 수(${M.MAX_RECORDS_PER_TABLE}건)를 초과했습니다.` };
    }
    const index = indexOpt || M.buildStateIndex(state);
    const fieldsById = index.fieldsByTableId.get(tbl.id)?.byId || new Map(tbl.fields.map((f) => [f.id, f]));
    const recordsById = index.recordMapsByTableId.get(tbl.id) || new Map(tbl.records.map((r) => [r.id, r]));
    const createdIds = [], createdRecords = [], dirtySet = new Set();
    let applied = 0, failed = 0, error = "";
    for (const { recordId, fieldId, value } of edits) {
      const fld = fieldsById.get(fieldId), rec = recordsById.get(recordId);
      const res = fld && rec ? M.validateCellValue(fld, value, state, index) : { ok: false, error: "대상 셀을 찾을 수 없습니다." };
      if (res.ok) { rec.values[fieldId] = res.value; dirtySet.add(recordId); applied += 1; } else { failed += 1; error ||= res.error; }
    }
    for (const rowValues of newRows) {
      const clean = {}; let rowOk = true;
      for (const fld of tbl.fields) {
        if (fld.type === "formula") continue;
        const empty = fld.type === "checkbox" ? false : (fld.type === "multiSelect" || fld.type === "relation") ? [] : "";
        if (Object.hasOwn(rowValues, fld.id)) {
          const res = M.validateCellValue(fld, rowValues[fld.id], state, index);
          if (res.ok) { clean[fld.id] = res.value; applied += 1; continue; }
          failed += 1; error ||= res.error;
        }
        const emptyRes = M.validateCellValue(fld, empty, state, index);
        if (!emptyRes.ok) { rowOk = false; failed += 1; error ||= emptyRes.error; break; }
        clean[fld.id] = emptyRes.value;
      }
      if (rowOk) {
        const seq = state.nextRecordSeq || tbl.records.length + 1;
        state.nextRecordSeq = seq + 1;
        const record = { id: `rec-${seq}`, values: clean };
        tbl.records.push(record); recordsById.set(record.id, record);
        createdIds.push(record.id); createdRecords.push(record);
      }
    }
    return applied > 0 || createdIds.length > 0 ? { ok: true, applied, createdIds, createdRecords, dirtyIds: Array.from(dirtySet), failed, error } : { ok: false, error: error || "붙여 넣을 칸이 없습니다." };
  }

  function collectDataRows(win, r1, r2) {
    const out = [];
    for (let r = r1; r <= r2; r += 1) if (win.recordAt(r - 1)) out.push(r);
    return out;
  }

  function extrapolateSeries(vals, count, field, forward) {
    const seq = forward ? vals : vals.slice().reverse(), last = seq[seq.length - 1];
    if (field.type === "number" && seq.every((x) => typeof x.raw === "number" && Number.isFinite(x.raw))) {
      if (seq.length === 1) return Array.from({ length: count }, () => last.raw);
      const step = seq[1].raw - seq[0].raw;
      if (seq.every((x, i) => i === 0 || Math.abs(x.raw - seq[i - 1].raw - step) < 1e-9)) {
        return Array.from({ length: count }, (_, i) => last.raw + step * (i + 1));
      }
    }
    if (field.type === "date") {
      const msList = seq.map((x) => parseIsoDateUtcMs(x.raw));
      if (msList.every((t) => t !== null)) {
        const stepMs = msList.length === 1 ? (forward ? MS_PER_DAY : -MS_PER_DAY) : msList[1] - msList[0];
        if (msList.every((t, i) => i < 2 || t - msList[i - 1] === stepMs)) {
          return Array.from({ length: count }, (_, i) => formatIsoDateUtc(msList[msList.length - 1] + stepMs * (i + 1)));
        }
      }
    }
    if (field.type === "text") {
      const disps = seq.map((x) => x.disp);
      const cycle = CYCLE_TABLES.find((tbl) => disps.every((d) => tbl.includes(d)));
      if (cycle) {
        const idxs = disps.map((d) => cycle.indexOf(d)), step = idxs.length === 1 ? (forward ? 1 : -1) : idxs[1] - idxs[0];
        return Array.from({ length: count }, (_, i) => cycle[(((idxs[idxs.length - 1] + step * (i + 1)) % cycle.length) + cycle.length) % cycle.length]);
      }
      const parts = disps.map((d) => SUFFIX_NUM_RX.exec(d));
      if (parts.every((m) => m && m[2].length <= MAX_FILL_EXTEND_DIGITS && m[1] === parts[0][1])) {
        const nums = parts.map((m) => Number(m[2])), step = nums.length === 1 ? (forward ? 1 : -1) : nums[1] - nums[0];
        if (nums.every((n, i) => i < 2 || n - nums[i - 1] === step)) {
          const padLen = parts[parts.length - 1][2].length, prefix = parts[parts.length - 1][1];
          return Array.from({ length: count }, (_, i) => prefix + String(Math.max(0, nums[nums.length - 1] + step * (i + 1))).padStart(padLen, "0"));
        }
      }
    }
    return Array.from({ length: count }, (_, i) => cloneValue(seq[i % seq.length].raw));
  }

  function pushHorizontalFill(edits, rec, dstCols, forward, srcStartC, srcEndC, fields, relationIds) {
    const srcSpan = srcEndC - srcStartC + 1;
    dstCols.forEach((c, idx) => {
      const dstFld = fields[c - 1], srcFld = fields[(forward ? srcStartC + (idx % srcSpan) : srcEndC - (idx % srcSpan)) - 1];
      if (!dstFld || !srcFld || dstFld.type === "formula") return;
      const sameType = dstFld.type === srcFld.type && (srcFld.type !== "relation" || dstFld.relationTableId === srcFld.relationTableId);
      edits.push({ recordId: rec.record.id, fieldId: dstFld.id, value: sameType ? cloneValue(rec.values[srcFld.id]) : parseFieldInput(dstFld, rec.displays[srcFld.id] ?? "", relationIds) });
    });
  }

  function buildFillEdits(mode, src, target, win, fields, relationIds) {
    const edits = [];
    if (mode === "down") {
      const rows = collectDataRows(win, src.r1, src.r2);
      if (!rows.length) return edits;
      let fromR = rows[0], dsts = rows.slice(1);
      if (rows.length === 1) {
        for (let r = rows[0] - 1; r >= 1; r -= 1) if (win.recordAt(r - 1)) { fromR = r; break; }
        if (fromR === rows[0]) return edits;
        dsts = [rows[0]];
      }
      const srcRec = win.recordAt(fromR - 1);
      for (const r of dsts) {
        const dstRec = win.recordAt(r - 1);
        for (let c = src.c1; c <= src.c2; c += 1) {
          const fld = fields[c - 1];
          if (fld && dstRec && fld.type !== "formula") edits.push({ recordId: dstRec.record.id, fieldId: fld.id, value: cloneValue(srcRec.values[fld.id]) });
        }
      }
      return edits;
    }
    if (mode === "right") {
      const fromC = src.c2 > src.c1 ? src.c1 : src.c1 - 1;
      if (fromC < 1) return edits;
      const dstCols = src.c2 > src.c1 ? Array.from({ length: src.c2 - src.c1 }, (_, i) => src.c1 + 1 + i) : [src.c1];
      for (const r of collectDataRows(win, src.r1, src.r2)) pushHorizontalFill(edits, win.recordAt(r - 1), dstCols, true, fromC, fromC, fields, relationIds);
      return edits;
    }
    if (target.r2 > src.r2 || target.r1 < src.r1) {
      const forward = target.r2 > src.r2, srcRows = collectDataRows(win, src.r1, src.r2);
      const dstRows = forward ? collectDataRows(win, src.r2 + 1, target.r2) : collectDataRows(win, target.r1, src.r1 - 1).reverse();
      if (!srcRows.length || !dstRows.length) return edits;
      for (let c = src.c1; c <= src.c2; c += 1) {
        const fld = fields[c - 1];
        if (!fld || fld.type === "formula") continue;
        const vals = srcRows.map((r) => { const rec = win.recordAt(r - 1); return { raw: rec.values[fld.id], disp: rec.displays[fld.id] }; });
        extrapolateSeries(vals, dstRows.length, fld, forward).forEach((v, i) => edits.push({ recordId: win.recordAt(dstRows[i] - 1).record.id, fieldId: fld.id, value: v }));
      }
      return edits;
    }
    const forward = target.c2 > src.c2;
    const dstCols = forward ? Array.from({ length: target.c2 - src.c2 }, (_, i) => src.c2 + 1 + i) : Array.from({ length: src.c1 - target.c1 }, (_, i) => src.c1 - 1 - i);
    for (const r of collectDataRows(win, src.r1, src.r2)) pushHorizontalFill(edits, win.recordAt(r - 1), dstCols, forward, src.c1, src.c2, fields, relationIds);
    return edits;
  }

  host.__EASYOFFICE_BASE_CLIPBOARD__ = Object.freeze({ MAX_MULTI_RANGES, serializeRanges, clearEditsOf, planPaste, applyPasteMutation, buildFillEdits });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
