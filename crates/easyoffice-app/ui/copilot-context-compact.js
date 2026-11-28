// FIPS 180-4 SHA-256 콘텐츠 영수증, O(N) 누적 바이트 기반 청크 정렬 이력 퇴출, 도구 루프 중복 제거 및 실패 요약 유틸리티.

(function (host) {
  "use strict";

  const DEFAULT_MAX_HISTORY = 16;
  const DEFAULT_CHUNK_SIZE = 8;
  const DEFAULT_MAX_HISTORY_BYTES = 48 * 1024;
  const DEFAULT_MAX_LOOP_BYTES = 24 * 1024;
  const MAX_HISTORY_ITEM_BYTES = 16 * 1024;
  const COMPACT_RECEIPT_THRESHOLD = 1024;

  // FIPS 180-4 §4.2.2 소수 세제곱근 상수
  const SHA256_K = new Uint32Array([
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
  ]);

  const SHA256_INIT = new Uint32Array([
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
    0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
  ]);

  const HEX_BYTE_LUT = Array.from({ length: 256 }, (_, b) => b.toString(16).padStart(2, "0"));
  const textEncoder = typeof host.TextEncoder === "function" ? new host.TextEncoder() : null;
  const workSchedule = new Uint32Array(64);
  const blockWords = new Uint32Array(16);

  function encodeUtf8(text) {
    const src = String(text ?? "");
    if (textEncoder) return textEncoder.encode(src);
    const bytes = [];
    for (let i = 0; i < src.length; i += 1) {
      let cp = src.charCodeAt(i);
      if (cp < 0x80) {
        bytes.push(cp);
        continue;
      }
      if (cp < 0x800) {
        bytes.push(0xc0 | (cp >> 6), 0x80 | (cp & 0x3f));
        continue;
      }
      if (cp >= 0xd800 && cp <= 0xdbff) {
        const low = i + 1 < src.length ? src.charCodeAt(i + 1) : 0;
        if (low >= 0xdc00 && low <= 0xdfff) {
          cp = 0x10000 + (((cp - 0xd800) << 10) | (low - 0xdc00));
          i += 1;
          bytes.push(
            0xf0 | (cp >> 18),
            0x80 | ((cp >> 12) & 0x3f),
            0x80 | ((cp >> 6) & 0x3f),
            0x80 | (cp & 0x3f),
          );
          continue;
        }
        bytes.push(0xef, 0xbf, 0xbd);
        continue;
      }
      if (cp >= 0xdc00 && cp <= 0xdfff) {
        bytes.push(0xef, 0xbf, 0xbd);
        continue;
      }
      bytes.push(0xe0 | (cp >> 12), 0x80 | ((cp >> 6) & 0x3f), 0x80 | (cp & 0x3f));
    }
    return new Uint8Array(bytes);
  }

  function utf8Len(text) {
    return encodeUtf8(text).length;
  }

  function clipUtf8(text, maxBytes) {
    const str = String(text ?? "");
    const limit = Number(maxBytes);
    if (!(limit > 0)) return "";
    const clipper = host.__EASYOFFICE_COPILOT_TEXT__?.clipUtf8Bytes;
    if (typeof clipper === "function") return clipper(str, limit);
    if (str.length * 3 <= limit) return str;
    let used = 0;
    let cursor = 0;
    while (cursor < str.length) {
      const lead = str.charCodeAt(cursor);
      let span = 1;
      let cost;
      if (lead < 0x80) {
        cost = 1;
      } else if (lead < 0x800) {
        cost = 2;
      } else if (lead >= 0xd800 && lead <= 0xdbff && cursor + 1 < str.length) {
        const trail = str.charCodeAt(cursor + 1);
        if (trail >= 0xdc00 && trail <= 0xdfff) {
          span = 2;
          cost = 4;
        } else {
          cost = 3;
        }
      } else {
        cost = 3;
      }
      if (used + cost > limit) break;
      used += cost;
      cursor += span;
    }
    return cursor >= str.length ? str : str.slice(0, cursor);
  }

  /** 순수 JS FIPS 180-4 SHA-256 다이제스트(64자 소문자 16진수). */
  function sha256Hex(text) {
    const msg = encodeUtf8(text);
    const bitLenHi = Math.floor((msg.length * 8) / 0x100000000);
    const bitLenLo = (msg.length * 8) >>> 0;
    const paddedLen = Math.ceil((msg.length + 9) / 64) * 64;
    const padded = new Uint8Array(paddedLen);
    padded.set(msg);
    padded[msg.length] = 0x80;

    const view = new DataView(padded.buffer);
    view.setUint32(paddedLen - 8, bitLenHi, false);
    view.setUint32(paddedLen - 4, bitLenLo, false);

    let h0 = SHA256_INIT[0];
    let h1 = SHA256_INIT[1];
    let h2 = SHA256_INIT[2];
    let h3 = SHA256_INIT[3];
    let h4 = SHA256_INIT[4];
    let h5 = SHA256_INIT[5];
    let h6 = SHA256_INIT[6];
    let h7 = SHA256_INIT[7];

    for (let offset = 0; offset < paddedLen; offset += 64) {
      for (let t = 0; t < 16; t += 1) {
        workSchedule[t] = view.getUint32(offset + t * 4, false);
      }
      for (let t = 16; t < 64; t += 1) {
        const w15 = workSchedule[t - 15];
        const w2 = workSchedule[t - 2];
        const s0 = ((w15 >>> 7) | (w15 << 25)) ^ ((w15 >>> 18) | (w15 << 14)) ^ (w15 >>> 3);
        const s1 = ((w2 >>> 17) | (w2 << 15)) ^ ((w2 >>> 19) | (w2 << 13)) ^ (w2 >>> 10);
        workSchedule[t] = (workSchedule[t - 16] + s0 + workSchedule[t - 7] + s1) | 0;
      }

      let a = h0;
      let b = h1;
      let c = h2;
      let d = h3;
      let e = h4;
      let f = h5;
      let g = h6;
      let h = h7;

      for (let t = 0; t < 64; t += 1) {
        const S1 = ((e >>> 6) | (e << 26)) ^ ((e >>> 11) | (e << 21)) ^ ((e >>> 25) | (e << 7));
        const ch = (e & f) ^ (~e & g);
        const temp1 = (h + S1 + ch + SHA256_K[t] + workSchedule[t]) | 0;
        const S0 = ((a >>> 2) | (a << 30)) ^ ((a >>> 13) | (a << 19)) ^ ((a >>> 22) | (a << 10));
        const maj = (a & b) ^ (a & c) ^ (b & c);
        const temp2 = (S0 + maj) | 0;
        h = g;
        g = f;
        f = e;
        e = (d + temp1) | 0;
        d = c;
        c = b;
        b = a;
        a = (temp1 + temp2) | 0;
      }

      h0 = (h0 + a) | 0;
      h1 = (h1 + b) | 0;
      h2 = (h2 + c) | 0;
      h3 = (h3 + d) | 0;
      h4 = (h4 + e) | 0;
      h5 = (h5 + f) | 0;
      h6 = (h6 + g) | 0;
      h7 = (h7 + h) | 0;
    }

    blockWords[0] = h0 >>> 0;
    blockWords[1] = h1 >>> 0;
    blockWords[2] = h2 >>> 0;
    blockWords[3] = h3 >>> 0;
    blockWords[4] = h4 >>> 0;
    blockWords[5] = h5 >>> 0;
    blockWords[6] = h6 >>> 0;
    blockWords[7] = h7 >>> 0;

    let hex = "";
    for (let i = 0; i < 8; i += 1) {
      const w = blockWords[i];
      hex += HEX_BYTE_LUT[(w >>> 24) & 0xff];
      hex += HEX_BYTE_LUT[(w >>> 16) & 0xff];
      hex += HEX_BYTE_LUT[(w >>> 8) & 0xff];
      hex += HEX_BYTE_LUT[w & 0xff];
    }
    return hex;
  }

  /**
   * 단일 패스 + 누적 바이트 테이블 기반 청크 정렬 이력 퇴출기.
   * 항상 앞에서부터 `chunkSize`의 배수 단위로만 잘라내어 프롬프트 캐시 접두 일관성을 보존한다.
   */
  function compactHistory(
    rawHistory,
    maxItems = DEFAULT_MAX_HISTORY,
    chunkSize = DEFAULT_CHUNK_SIZE,
    maxBytes = DEFAULT_MAX_HISTORY_BYTES,
  ) {
    if (!Array.isArray(rawHistory) || rawHistory.length === 0) return [];
    const rawStep = Math.max(2, Number(chunkSize) || DEFAULT_CHUNK_SIZE);
    const step = rawStep - (rawStep % 2);
    const limitItems = Math.max(1, Number(maxItems) || DEFAULT_MAX_HISTORY);
    const limitBytes = Math.max(256, Number(maxBytes) || DEFAULT_MAX_HISTORY_BYTES);

    const sanitized = [];
    const prefixBytes = [0];
    for (const entry of rawHistory) {
      if (!entry || typeof entry !== "object") continue;
      const role = entry.role === "assistant" ? "assistant" : "user";
      const text = clipUtf8(String(entry.text ?? entry.content ?? "").trim(), MAX_HISTORY_ITEM_BYTES);
      if (!text) continue;
      sanitized.push({ role, text });
      prefixBytes.push(prefixBytes[prefixBytes.length - 1] + utf8Len(text) + 16);
    }

    const totalLen = sanitized.length;
    if (totalLen === 0) return [];
    const totalBytes = prefixBytes[totalLen];
    const minKeep = Math.min(2, totalLen);
    const maxDrop = totalLen - minKeep;

    let dropStart = 0;
    if (totalLen > limitItems && maxDrop > 0) {
      const surplus = totalLen - limitItems;
      const alignedDrop = Math.ceil(surplus / step) * step;
      dropStart = Math.min(maxDrop, alignedDrop);
    }
    while (dropStart + step <= maxDrop && totalBytes - prefixBytes[dropStart] > limitBytes) {
      dropStart += step;
    }
    if (totalBytes - prefixBytes[dropStart] > limitBytes) {
      dropStart = maxDrop;
    }
    return sanitized.slice(dropStart);
  }

  function cmpCodeUnits(a, b) {
    return a < b ? -1 : a > b ? 1 : 0;
  }

  function intOr(raw, fallback, minVal = 0) {
    const num = Number(raw);
    return Number.isFinite(num) ? Math.max(minVal, Math.floor(num)) : fallback;
  }

  function canonicalExtraFields(tc, consumedKeys) {
    if (!tc || typeof tc !== "object") return "";
    const extraKeys = Object.keys(tc)
      .filter((k) => k !== "name" && !consumedKeys.has(k) && tc[k] !== undefined)
      .sort(cmpCodeUnits);
    if (extraKeys.length === 0) return "";
    const extraObj = {};
    for (const k of extraKeys) {
      const v = tc[k];
      extraObj[k] = typeof v === "string" ? v.trim() : v;
    }
    return JSON.stringify(extraObj);
  }

  const TOOL_KEY_BUILDERS = {
    read_sheet_range(tc) {
      const sheet = String(tc?.sheet || "").trim();
      const range = String(tc?.range || "").trim().toUpperCase();
      return { base: `${sheet}|${range}`, consumed: new Set(["sheet", "range"]) };
    },
    find_sheet_cells(tc) {
      const sheet = String(tc?.sheet || "").trim();
      const query = String(tc?.query || "").trim().replace(/\s+/g, " ");
      return { base: `${sheet}|${query}`, consumed: new Set(["sheet", "query"]) };
    },
    read_doc_blocks(tc) {
      const s = intOr(tc?.startIndex, 0, 0);
      const e = intOr(tc?.endIndex, s, s);
      return { base: `${s}:${e}`, consumed: new Set(["startIndex", "endIndex"]) };
    },
    search_pdf_pages(tc) {
      return { base: String(tc?.query || "").trim().replace(/\s+/g, " "), consumed: new Set(["query"]) };
    },
    read_slides(tc) {
      const rawStart = tc?.start !== undefined ? tc.start : tc?.startIndex;
      const s = intOr(rawStart, 0, 0);
      const c = intOr(tc?.count, 5, 1);
      return { base: `${s}:${c}`, consumed: new Set(["start", "startIndex", "count"]) };
    },
    read_base_records(tc) {
      const tbl = String(tc?.table || "").trim();
      const q = String(tc?.query || "").trim().replace(/\s+/g, " ");
      const off = intOr(tc?.offset, 0, 0);
      const lim = intOr(tc?.limit, 50, 1);
      return { base: `${tbl}|${q}|${off}:${lim}`, consumed: new Set(["table", "query", "offset", "limit"]) };
    },
  };

  function normalizeToolKey(name, tc) {
    const key = String(name || "").trim();
    const builder = TOOL_KEY_BUILDERS[key];
    if (!builder) {
      return `${key}:${canonicalExtraFields(tc, new Set())}`;
    }
    const { base, consumed } = builder(tc);
    const extra = canonicalExtraFields(tc, consumed);
    return extra ? `${key}:${base}|${extra}` : `${key}:${base}`;
  }

  function summarizeOpTarget(op) {
    if (!op || typeof op !== "object") return "invalid";
    const kind = String(op.kind || op.op || op.type || "unknown");
    const parts = [];
    if (op.sheet) parts.push(clipUtf8(String(op.sheet), 32));
    if (op.range) parts.push(clipUtf8(String(op.range), 32));
    else if (op.coord) parts.push(clipUtf8(String(op.coord), 16));
    else if (op.dataRange) parts.push(clipUtf8(String(op.dataRange), 32));
    else if (op.sourceRange) parts.push(`${clipUtf8(String(op.sourceRange), 24)}->${clipUtf8(String(op.destCell || ""), 12)}`);
    else if (Number.isInteger(op.slideIndex)) parts.push(`slide#${op.slideIndex}`);
    else if (Number.isInteger(op.index)) parts.push(`#${op.index}`);
    else if (Number.isInteger(op.startIndex)) parts.push(`#${op.startIndex}..#${op.endIndex ?? op.startIndex}`);
    else if (op.id) parts.push(clipUtf8(String(op.id), 24));
    if (Array.isArray(op.cells)) parts.push(`${op.cells.length}cells`);
    else if (Array.isArray(op.replacements)) parts.push(`${op.replacements.length}reps`);
    if (typeof op.search === "string" && op.search) {
      parts.push(`"${clipUtf8(op.search, 64)}"`);
    }
    return parts.length > 0 ? `${kind}(${parts.join(":")})` : kind;
  }

  function formatCompactReceipt(prefix, hashHex, byteSize) {
    return `${prefix} sha256=${hashHex.slice(0, 12)} (${byteSize}B 생략)`;
  }

  /**
   * 턴 내 에이전트 루프 상태(읽기 도구 중복 캐시·검증 오류 요약·단계 바이트 상한 관리)를 생성한다.
   */
  function createLoopCompactor({ maxLoopBytes = DEFAULT_MAX_LOOP_BYTES } = {}) {
    const budgetBytes = Math.max(512, Number(maxLoopBytes) || DEFAULT_MAX_LOOP_BYTES);
    const readCache = new Map();

    async function runCachedReadTool(mod, tc, executorFn) {
      const name = String(tc?.name || "");
      const canonical = normalizeToolKey(name, tc);
      const cacheKey = `${String(mod || "")}|${canonical}`;
      const hit = readCache.get(cacheKey);
      if (hit) {
        return {
          cached: true,
          name,
          receipt: `[도구 캐시 영수증] ${name}(${hit.argsSummary}) sha256=${hit.sha256.slice(0, 12)} (앞선 단계 ${hit.bytes}B 동일 결과 재사용)`,
        };
      }
      const result = await executorFn(mod, name, tc);
      const payloadJson = JSON.stringify(result);
      const sha = sha256Hex(payloadJson);
      const argsSummary = clipUtf8(canonical.slice(name.length + 1), 64);
      readCache.set(cacheKey, { sha256: sha, bytes: utf8Len(payloadJson), argsSummary });
      return { cached: false, name, result, sha256: sha };
    }

    function summarizeValidationFailure(res, normalizedOps, issues) {
      const opsList = Array.isArray(normalizedOps) ? normalizedOps : [];
      const targets = opsList.map(summarizeOpTarget);
      const shownTargets = targets.slice(0, 4).join(", ");
      const overflowTargets = targets.length > 4 ? ` 외 ${targets.length - 4}건` : "";
      const summary = Array.isArray(issues) ? issues.slice(0, 6).join("; ") : String(issues || "");
      const replyLead = clipUtf8(String(res?.reply || "").trim(), 120);
      const opSummary = `연산 검증 실패(${targets.length}건: ${clipUtf8(shownTargets + overflowTargets, 80)})`;
      return {
        assistantText: replyLead ? `${replyLead} [${opSummary}]` : opSummary,
        userText: `[자동 검증 게이트 오류] 대상 [${shownTargets}${overflowTargets}]: ${summary}. 원문 JSON은 생략되었으며, 오류를 수정해 유효한 operations만 다시 작성하십시오.`,
      };
    }

    function summarizeDroppedOperations(res) {
      const dropped = Number(res?.droppedOperations) || 0;
      const reasons = Array.isArray(res?.droppedReasons) ? res.droppedReasons.slice(0, 8) : [];
      const detail = reasons.length > 0 ? reasons.join("; ") : "엔진 입력 규칙(좌표·범위·유일 검색·상한) 불일치";
      const replyLead = clipUtf8(String(res?.reply || "").trim(), 120);
      return {
        assistantText: replyLead || `일부 연산 거부됨 (${dropped}건)`,
        userText: `[엔진 연산 검증 거부(${dropped}건)] ${detail}. 거절 사유를 반영해 유효한 operations만 다시 작성하십시오.`,
      };
    }

    function pushStepPair(loopSteps, assistantText, userText) {
      if (!Array.isArray(loopSteps)) return;
      loopSteps.push(
        { role: "assistant", text: clipUtf8(String(assistantText ?? ""), MAX_HISTORY_ITEM_BYTES) },
        { role: "user", text: clipUtf8(String(userText ?? ""), MAX_HISTORY_ITEM_BYTES) },
      );

      let totalBytes = 0;
      for (const step of loopSteps) totalBytes += utf8Len(step.text);

      for (let i = 0; i + 2 < loopSteps.length && totalBytes > budgetBytes; i += 1) {
        const current = loopSteps[i].text;
        const currentBytes = utf8Len(current);
        if (currentBytes <= COMPACT_RECEIPT_THRESHOLD) continue;
        const receipt = formatCompactReceipt("[단계 영수증]", sha256Hex(current), currentBytes);
        const saved = currentBytes - utf8Len(receipt);
        if (saved > 0) {
          loopSteps[i].text = receipt;
          totalBytes -= saved;
        }
      }
    }

    return {
      runCachedReadTool,
      summarizeValidationFailure,
      summarizeDroppedOperations,
      pushStepPair,
    };
  }

  /**
   * 직전 답변 평가 한 줄이 있는 경우 질문 바이트 상한 내에서 질문을 자른 뒤 꼬리에 덧붙인다.
   */
  function withFeedbackNote(prompt, note, maxBytes) {
    const cleanPrompt = String(prompt ?? "");
    const cleanNote = String(note ?? "").trim();
    if (!cleanNote) return cleanPrompt;
    const suffix = "\n" + cleanNote;
    const room = Math.max(0, Number(maxBytes) - utf8Len(suffix));
    return clipUtf8(cleanPrompt, room) + suffix;
  }

  host.__EASYOFFICE_COPILOT_CONTEXT_COMPACT__ = {
    withFeedbackNote,
    sha256Hex,
    compactHistory,
    normalizeToolKey,
    summarizeOpTarget,
    createLoopCompactor,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
