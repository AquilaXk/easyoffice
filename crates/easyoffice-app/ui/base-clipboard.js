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

  function uniqueSortedNumbers(ranges, pickRange) {
    const set = new Set();
    for (const r of ranges) {
      const [lo, hi] = pickRange(r);
      for (let v = lo; v <= hi; v += 1) set.add(v);
    }
    return Array.from(set).sort(ascNum);
  }

  function serializeRanges(ranges, win, fields, toTsv) {
    if (!ranges || ranges.length === 0) return { ok: true, text: "" };
    const first = ranges[0];
    const sameCols = ranges.every((r) => r.c1 === first.c1 && r.c2 === first.c2);
    const sameRows = !sameCols && ranges.every((r) => r.r1 === first.r1 && r.r2 === first.r2);
    if (!sameCols && !sameRows) {
      return { ok: false, error: "다중 선택 영역의 행 또는 열 범위가 서로 달라 복사할 수 없습니다." };
    }
    const rowIds = sameCols
      ? uniqueSortedNumbers(ranges, (r) => [r.r1, r.r2])
      : Array.from({ length: first.r2 - first.r1 + 1 }, (_, i) => first.r1 + i);
    const colIds = sameCols
      ? Array.from({ length: first.c2 - first.c1 + 1 }, (_, i) => first.c1 + i)
      : uniqueSortedNumbers(ranges, (r) => [r.c1, r.c2]);
    const matrix = [];
    for (const r of rowIds) {
      const rec = win.recordAt(r - 1);
      if (rec) matrix.push(colIds.map((c) => rec.displays[fields[c - 1].id]));
    }
    return { ok: true, text: toTsv(matrix) };
  }

  function mapUniqueEditableCells(ranges, win, fields, produceValue) {
    const edits = [], visited = new Set();
    for (const box of ranges) {
      for (let r = box.r1; r <= box.r2; r += 1) {
        const rec = win.recordAt(r - 1);
        if (!rec) continue;
        for (let c = box.c1; c <= box.c2; c += 1) {
          const field = fields[c - 1];
          if (!field || field.type === "formula") continue;
          const cellKey = rec.record.id + "\0" + field.id;
          if (!visited.has(cellKey)) { visited.add(cellKey); edits.push({ recordId: rec.record.id, fieldId: field.id, value: produceValue(field) }); }
        }
      }
    }
    return edits;
  }

  const clearEditsOf = (ranges, win, fields, emptyValueOf) =>
    mapUniqueEditableCells(ranges, win, fields, (field) => emptyValueOf(field));

  function planPaste(rows, ranges, win, fields, relationIds, appendOnly = false) {
    const tail = ranges?.[ranges.length - 1] || { r1: 1, c1: 1, r2: 1, c2: 1 };
    const isScalar = rows.length === 1 && rows[0].length === 1;
    const isMulti = (ranges?.length || 0) > 1 || tail.r1 !== tail.r2 || tail.c1 !== tail.c2;
    if (!appendOnly && isScalar && isMulti) {
      const raw = rows[0][0];
      return {
        edits: mapUniqueEditableCells(ranges, win, fields, (fld) => parseFieldInput(fld, raw, relationIds)),
        newRows: [], startC: tail.c1, endExistingR: tail.r2, endC: tail.c2, singleFill: true,
      };
    }
    const edits = [], newRows = [], startC = appendOnly ? 1 : tail.c1, totalRows = win.count;
    let cursorR = appendOnly ? totalRows + 1 : tail.r1, endExistingR = 0, endC = startC;
    for (const rowCells of rows) {
      while (cursorR <= totalRows && win.isGroup(cursorR - 1)) cursorR += 1;
      const span = Math.min(rowCells.length, fields.length - startC + 1);
      if (span > 0) endC = Math.max(endC, startC + span - 1);
      if (cursorR <= totalRows) {
        const rec = win.recordAt(cursorR - 1);
        for (let offset = 0; offset < span; offset += 1) {
          const fld = fields[startC + offset - 1];
          if (rec && fld && fld.type !== "formula") edits.push({ recordId: rec.record.id, fieldId: fld.id, value: parseFieldInput(fld, rowCells[offset], relationIds) });
        }
        endExistingR = cursorR; cursorR += 1;
      } else {
        const recordDraft = {};
        for (let offset = 0; offset < span; offset += 1) {
          const fld = fields[startC + offset - 1];
          if (fld && fld.type !== "formula") recordDraft[fld.id] = parseFieldInput(fld, rowCells[offset], relationIds);
        }
        newRows.push(recordDraft);
      }
    }
    return { edits, newRows, startC, endExistingR, endC, singleFill: false };
  }

  const emptyDefaultFor = (fld) =>
    fld.type === "checkbox" ? false : (fld.type === "multiSelect" || fld.type === "relation") ? [] : "";

  function applyPasteMutation(M, state, tbl, edits, newRows, indexOpt) {
    if (newRows.length > 0 && tbl.records.length + newRows.length > M.MAX_RECORDS_PER_TABLE) {
      return { ok: false, error: `테이블당 최대 레코드 수(${M.MAX_RECORDS_PER_TABLE}건)를 초과했습니다.` };
    }
    const index = indexOpt || M.buildStateIndex(state);
    const fieldsById = index.fieldsByTableId.get(tbl.id)?.byId || new Map(tbl.fields.map((f) => [f.id, f]));
    const recordsById = index.recordMapsByTableId.get(tbl.id) || new Map(tbl.records.map((r) => [r.id, r]));
    const createdIds = [], createdRecords = [], dirtySet = new Set();
    let applied = 0, failed = 0, firstError = "";
    for (const edit of edits) {
      const fld = fieldsById.get(edit.fieldId), rec = recordsById.get(edit.recordId);
      const check = fld && rec ? M.validateCellValue(fld, edit.value, state, index) : { ok: false, error: "대상 셀을 찾을 수 없습니다." };
      if (check.ok) { rec.values[edit.fieldId] = check.value; dirtySet.add(edit.recordId); applied += 1; }
      else { failed += 1; firstError ||= check.error; }
    }
    for (const draft of newRows) {
      const sanitized = {}; let rowValid = true;
      for (const fld of tbl.fields) {
        if (fld.type === "formula") continue;
        if (Object.hasOwn(draft, fld.id)) {
          const check = M.validateCellValue(fld, draft[fld.id], state, index);
          if (check.ok) { sanitized[fld.id] = check.value; applied += 1; continue; }
          failed += 1; firstError ||= check.error;
        }
        const fallback = M.validateCellValue(fld, emptyDefaultFor(fld), state, index);
        if (!fallback.ok) { rowValid = false; failed += 1; firstError ||= fallback.error; break; }
        sanitized[fld.id] = fallback.value;
      }
      if (!rowValid) continue;
      const seq = state.nextRecordSeq || tbl.records.length + 1;
      state.nextRecordSeq = seq + 1;
      const record = { id: `rec-${seq}`, values: sanitized };
      tbl.records.push(record); recordsById.set(record.id, record);
      createdIds.push(record.id); createdRecords.push(record);
    }
    return applied > 0 || createdIds.length > 0
      ? { ok: true, applied, createdIds, createdRecords, dirtyIds: Array.from(dirtySet), failed, error: firstError }
      : { ok: false, error: firstError || "붙여 넣을 칸이 없습니다." };
  }

  function dataRowIndices(win, r1, r2) {
    const rows = [];
    for (let r = r1; r <= r2; r += 1) if (win.recordAt(r - 1)) rows.push(r);
    return rows;
  }

  function extrapolateArithmetic(nums, count, fallbackStep) {
    const delta = nums.length === 1 ? fallbackStep : nums[1] - nums[0];
    if (!nums.every((n, idx) => idx < 2 || Math.abs(n - nums[idx - 1] - delta) < 1e-9)) return null;
    const tail = nums[nums.length - 1];
    return Array.from({ length: count }, (_, i) => tail + delta * (i + 1));
  }

  function extrapolateSeries(samples, count, field, forward) {
    const ordered = forward ? samples : samples.slice().reverse();
    if (field.type === "number" && ordered.every((s) => typeof s.raw === "number" && Number.isFinite(s.raw))) {
      const out = extrapolateArithmetic(ordered.map((s) => s.raw), count, 0);
      if (out) return out;
    }
    if (field.type === "date") {
      const epochList = ordered.map((s) => parseIsoDateUtcMs(s.raw));
      if (epochList.every((ms) => ms !== null)) {
        const msOut = extrapolateArithmetic(epochList, count, forward ? MS_PER_DAY : -MS_PER_DAY);
        if (msOut) return msOut.map(formatIsoDateUtc);
      }
    }
    if (field.type === "text") {
      const labels = ordered.map((s) => s.disp);
      const cycle = CYCLE_TABLES.find((tbl) => labels.every((lbl) => tbl.includes(lbl)));
      if (cycle) {
        const pos = labels.map((lbl) => cycle.indexOf(lbl)), step = pos.length === 1 ? (forward ? 1 : -1) : pos[1] - pos[0], anchor = pos[pos.length - 1];
        return Array.from({ length: count }, (_, i) => cycle[(((anchor + step * (i + 1)) % cycle.length) + cycle.length) % cycle.length]);
      }
      const parsed = labels.map((lbl) => SUFFIX_NUM_RX.exec(lbl));
      if (parsed.every((m) => m && m[2].length <= MAX_FILL_EXTEND_DIGITS && m[1] === parsed[0][1])) {
        const numsOut = extrapolateArithmetic(parsed.map((m) => Number(m[2])), count, forward ? 1 : -1);
        if (numsOut) {
          const pad = parsed[parsed.length - 1][2].length, prefix = parsed[parsed.length - 1][1];
          return numsOut.map((val) => prefix + String(Math.max(0, Math.round(val))).padStart(pad, "0"));
        }
      }
    }
    return Array.from({ length: count }, (_, i) => cloneValue(ordered[i % ordered.length].raw));
  }

  function fillRecordAcrossCols(edits, rec, dstCols, forward, c1, c2, fields, relationIds) {
    const span = c2 - c1 + 1;
    dstCols.forEach((dstC, idx) => {
      const dstFld = fields[dstC - 1], srcFld = fields[(forward ? c1 + (idx % span) : c2 - (idx % span)) - 1];
      if (!dstFld || !srcFld || dstFld.type === "formula") return;
      const compatible = dstFld.type === srcFld.type && (srcFld.type !== "relation" || dstFld.relationTableId === srcFld.relationTableId);
      edits.push({ recordId: rec.record.id, fieldId: dstFld.id, value: compatible ? cloneValue(rec.values[srcFld.id]) : parseFieldInput(dstFld, rec.displays[srcFld.id] ?? "", relationIds) });
    });
  }

  function buildFillEdits(mode, src, target, win, fields, relationIds) {
    const edits = [], srcRows = dataRowIndices(win, src.r1, src.r2);
    if (!srcRows.length) return edits;
    if (mode === "down") {
      let anchorRow = srcRows[0], destRows = srcRows.slice(1);
      if (srcRows.length === 1) {
        anchorRow = dataRowIndices(win, 1, srcRows[0] - 1).pop() || 0;
        if (!anchorRow) return edits;
        destRows = [srcRows[0]];
      }
      const srcRec = win.recordAt(anchorRow - 1);
      for (const r of destRows) {
        const dstRec = win.recordAt(r - 1);
        for (let c = src.c1; c <= src.c2; c += 1) {
          const fld = fields[c - 1];
          if (fld && dstRec && fld.type !== "formula") edits.push({ recordId: dstRec.record.id, fieldId: fld.id, value: cloneValue(srcRec.values[fld.id]) });
        }
      }
      return edits;
    }
    if (mode === "right") {
      const srcC = src.c2 > src.c1 ? src.c1 : src.c1 - 1;
      if (srcC < 1) return edits;
      const dstCols = src.c2 > src.c1 ? Array.from({ length: src.c2 - src.c1 }, (_, i) => src.c1 + 1 + i) : [src.c1];
      for (const r of srcRows) fillRecordAcrossCols(edits, win.recordAt(r - 1), dstCols, true, srcC, srcC, fields, relationIds);
      return edits;
    }
    if (target.r2 > src.r2 || target.r1 < src.r1) {
      const forward = target.r2 > src.r2;
      const destRows = forward ? dataRowIndices(win, src.r2 + 1, target.r2) : dataRowIndices(win, target.r1, src.r1 - 1).reverse();
      if (!destRows.length) return edits;
      for (let c = src.c1; c <= src.c2; c += 1) {
        const fld = fields[c - 1];
        if (!fld || fld.type === "formula") continue;
        const samples = srcRows.map((r) => { const rec = win.recordAt(r - 1); return { raw: rec.values[fld.id], disp: rec.displays[fld.id] }; });
        extrapolateSeries(samples, destRows.length, fld, forward).forEach((v, i) => edits.push({ recordId: win.recordAt(destRows[i] - 1).record.id, fieldId: fld.id, value: v }));
      }
      return edits;
    }
    const forward = target.c2 > src.c2;
    const dstCols = forward ? Array.from({ length: target.c2 - src.c2 }, (_, i) => src.c2 + 1 + i) : Array.from({ length: src.c1 - target.c1 }, (_, i) => src.c1 - 1 - i);
    for (const r of srcRows) fillRecordAcrossCols(edits, win.recordAt(r - 1), dstCols, forward, src.c1, src.c2, fields, relationIds);
    return edits;
  }

  host.__EASYOFFICE_BASE_CLIPBOARD__ = Object.freeze({ MAX_MULTI_RANGES, serializeRanges, clearEditsOf, planPaste, applyPasteMutation, buildFillEdits });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
