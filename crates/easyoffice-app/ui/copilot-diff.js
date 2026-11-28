// 참조 구현: dream-num/univer-office-copilot (Apache-2.0, Copyright DreamNum Co., Ltd., `web/src/features/copilot/turn-changes.tsx`, see THIRD_PARTY_NOTICES.md)
// 단어·공백·기호 토큰 기반 최소 공통 부분 수열(LCS) diff 및 대기 변경 수락/거절 상태 머신(PD-268).
// 한 번의 비교에서 앞뒤 공통 토큰을 먼저 떼어 낸 뒤 남는 내부 구간만 평탄 `Uint32Array` DP 표로 정렬하며, 상한 초과 시 단일 치환으로 처리한다.

(function (host) {
  "use strict";

  const MAX_DIFF_CHARS = 24000;
  const MAX_DP_CELLS = 1_000_000;
  const TOKEN_RE = /\s+|[\p{L}\p{N}_]+|[^\s\p{L}\p{N}_]/gu;

  const textTokens = (text) => String(text ?? "").match(TOKEN_RE) ?? [];

  function pushSpan(spans, kind, token) {
    const tail = spans[spans.length - 1];
    if (tail && tail.kind === kind) tail.items.push(token);
    else spans.push({ kind, items: [token] });
  }

  function alignTokenSlice(lhs, rhs) {
    const spans = [];
    let prefix = 0;
    while (prefix < lhs.length && prefix < rhs.length && lhs[prefix] === rhs[prefix]) {
      prefix += 1;
    }
    let suffix = 0;
    while (
      suffix < lhs.length - prefix &&
      suffix < rhs.length - prefix &&
      lhs[lhs.length - 1 - suffix] === rhs[rhs.length - 1 - suffix]
    ) {
      suffix += 1;
    }

    for (let i = 0; i < prefix; i += 1) pushSpan(spans, "equal", lhs[i]);

    const midL = lhs.slice(prefix, lhs.length - suffix);
    const midR = rhs.slice(prefix, rhs.length - suffix);
    const n = midL.length;
    const m = midR.length;

    if (n === 0 && m > 0) {
      spans.push({ kind: "insert", items: midR });
    } else if (m === 0 && n > 0) {
      spans.push({ kind: "delete", items: midL });
    } else if ((n + 1) * (m + 1) <= MAX_DP_CELLS) {
      const stride = m + 1;
      const dp = new Uint32Array((n + 1) * stride);
      for (let i = n - 1; i >= 0; i -= 1) {
        const row = i * stride;
        const nextRow = (i + 1) * stride;
        for (let j = m - 1; j >= 0; j -= 1) {
          dp[row + j] = midL[i] === midR[j]
            ? dp[nextRow + j + 1] + 1
            : Math.max(dp[nextRow + j], dp[row + j + 1]);
        }
      }
      let i = 0;
      let j = 0;
      while (i < n && j < m) {
        if (midL[i] === midR[j]) {
          pushSpan(spans, "equal", midL[i]);
          i += 1;
          j += 1;
        } else if (dp[(i + 1) * stride + j] >= dp[i * stride + j + 1]) {
          pushSpan(spans, "delete", midL[i]);
          i += 1;
        } else {
          pushSpan(spans, "insert", midR[j]);
          j += 1;
        }
      }
      for (; i < n; i += 1) pushSpan(spans, "delete", midL[i]);
      for (; j < m; j += 1) pushSpan(spans, "insert", midR[j]);
    } else {
      if (n > 0) spans.push({ kind: "delete", items: midL });
      if (m > 0) spans.push({ kind: "insert", items: midR });
    }

    for (let i = lhs.length - suffix; i < lhs.length; i += 1) pushSpan(spans, "equal", lhs[i]);
    return spans;
  }

  /**
   * `before`를 `after`로 바꾸는 토큰 편집 목록을 계산한다(오프셋은 `before` 기준, 공백만 사이에 둔 인접 편집은 병합).
   */
  function textEdits(before, after) {
    const spans = alignTokenSlice(textTokens(before), textTokens(after));
    const edits = [];
    let offset = 0;
    let idx = 0;

    while (idx < spans.length) {
      if (spans[idx].kind === "equal") {
        offset += spans[idx].items.join("").length;
        idx += 1;
        continue;
      }
      const from = offset;
      let replacement = "";
      while (idx < spans.length && spans[idx].kind !== "equal") {
        const piece = spans[idx].items.join("");
        if (spans[idx].kind === "delete") offset += piece.length;
        else replacement += piece;
        idx += 1;
      }
      const prev = edits[edits.length - 1];
      const gap = prev ? before.slice(prev.to, from) : "";
      if (prev && /^\s+$/.test(gap)) {
        prev.text += gap + replacement;
        prev.to = offset;
      } else {
        edits.push({ from, text: replacement, to: offset });
      }
    }
    return edits;
  }

  // 글자 수 상한 초과 시 앞뒤 공통 UTF-16 코드를 떼고 서로게이트 경계를 지켜 단일 편집을 만든다.
  function wholeEdit(before, after) {
    let prefix = 0;
    while (prefix < before.length && prefix < after.length && before.charCodeAt(prefix) === after.charCodeAt(prefix)) {
      prefix += 1;
    }
    let suffix = 0;
    while (
      suffix < before.length - prefix &&
      suffix < after.length - prefix &&
      before.charCodeAt(before.length - 1 - suffix) === after.charCodeAt(after.length - 1 - suffix)
    ) {
      suffix += 1;
    }
    if (before.length === after.length && prefix === before.length) return [];
    const splitsSurrogate = (s, at) => {
      if (at <= 0 || at >= s.length) return false;
      const hi = s.charCodeAt(at - 1);
      const lo = s.charCodeAt(at);
      return hi >= 0xd800 && hi <= 0xdbff && lo >= 0xdc00 && lo <= 0xdfff;
    };
    while (prefix > 0 && (splitsSurrogate(before, prefix) || splitsSurrogate(after, prefix))) prefix -= 1;
    while (suffix > 0 && (splitsSurrogate(before, before.length - suffix) || splitsSurrogate(after, after.length - suffix))) suffix -= 1;
    return [{ from: prefix, text: after.slice(prefix, after.length - suffix), to: before.length - suffix }];
  }

  function boundedEdits(before, after) {
    if (before.length > MAX_DIFF_CHARS || after.length > MAX_DIFF_CHARS) return wholeEdit(before, after);
    return textEdits(before, after);
  }

  /**
   * 화면 표시용 `{ kind: "equal" | "delete" | "insert", text }` 세그먼트 배열을 생성한다.
   */
  function diffSegments(before, after) {
    const src = String(before ?? "");
    const dst = String(after ?? "");
    const edits = boundedEdits(src, dst);
    const segments = [];
    let cursor = 0;
    for (const edit of edits) {
      if (edit.from > cursor) segments.push({ kind: "equal", text: src.slice(cursor, edit.from) });
      if (edit.to > edit.from) segments.push({ kind: "delete", text: src.slice(edit.from, edit.to) });
      if (edit.text) segments.push({ kind: "insert", text: edit.text });
      cursor = edit.to;
    }
    if (cursor < src.length) segments.push({ kind: "equal", text: src.slice(cursor) });
    return segments;
  }

  /**
   * 대기 중인 변경 제안을 수락/거절하는 단건 리뷰 상태 머신. 성공(`applied` 또는 `unchanged`) 시에만 대기 상태를 비운다.
   */
  function createChangeReview({ accept, withdraw }) {
    let pendingChange = null;
    const resolveWith = async (mode) => {
      const target = pendingChange;
      if (!target) return null;
      const outcome = mode === "reject" ? await withdraw(target) : await accept(target);
      if (outcome?.status === "applied" || outcome?.status === "unchanged") {
        pendingChange = null;
      }
      return outcome;
    };
    return {
      set(change) {
        pendingChange = change;
      },
      get pending() {
        return pendingChange;
      },
      accept: () => resolveWith("accept"),
      reject: () => resolveWith("reject"),
    };
  }

  host.__EASYOFFICE_COPILOT_DIFF__ = Object.freeze({
    MAX_DIFF_CHARS, textTokens, textEdits, boundedEdits, diffSegments, createChangeReview,
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
