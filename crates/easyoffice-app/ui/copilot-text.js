// ECMA-262 §6.1.4(UTF-16 코드 단위·서로게이트 쌍) 및 RFC 3629 §3(UTF-8 바이트 길이) 기반 텍스트 경계 절단 유틸리티.

(function (host) {
  "use strict";

  const HIGH_SURROGATE_START = 0xd800;
  const HIGH_SURROGATE_END = 0xdbff;
  const LOW_SURROGATE_START = 0xdc00;
  const LOW_SURROGATE_END = 0xdfff;

  // 코파일럿 요청 JSON 직렬화 시 짝 없는 서로게이트가 잘리지 않도록 코드 포인트(UTF-16 1 또는 2단위) 간격을 구한다.
  function codePointSpanAt(str, offset) {
    const lead = str.charCodeAt(offset);
    if (lead >= HIGH_SURROGATE_START && lead <= HIGH_SURROGATE_END && offset + 1 < str.length) {
      const trail = str.charCodeAt(offset + 1);
      if (trail >= LOW_SURROGATE_START && trail <= LOW_SURROGATE_END) {
        return 2;
      }
    }
    return 1;
  }

  function clipCodePoints(value, max) {
    const str = String(value ?? "");
    const limit = Number(max);
    if (!(limit > 0)) return "";
    if (str.length <= limit) return str;
    let cursor = 0;
    for (let count = 0; count < limit && cursor < str.length; count += 1) {
      cursor += codePointSpanAt(str, cursor);
    }
    return cursor >= str.length ? str : str.slice(0, cursor);
  }

  function utf8ByteCost(cp) {
    if (cp < 0x80) return 1;
    if (cp < 0x800) return 2;
    return cp < 0x10000 ? 3 : 4;
  }

  // 엔진 질문 바이트 상한(MAX_PROMPT_BYTES)에 맞춰 UTF-8 누적 바이트와 코드 포인트 경계를 동시에 지킨다.
  function clipUtf8Bytes(value, maxBytes) {
    const str = String(value ?? "");
    const limit = Number(maxBytes);
    if (!(limit > 0)) return "";
    if (str.length * 3 <= limit) return str;
    let used = 0;
    let cursor = 0;
    while (cursor < str.length) {
      const span = codePointSpanAt(str, cursor);
      const cost = utf8ByteCost(str.codePointAt(cursor));
      if (used + cost > limit) break;
      used += cost;
      cursor += span;
    }
    return cursor >= str.length ? str : str.slice(0, cursor);
  }

  host.__EASYOFFICE_COPILOT_TEXT__ = Object.freeze({ clipCodePoints, clipUtf8Bytes });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
