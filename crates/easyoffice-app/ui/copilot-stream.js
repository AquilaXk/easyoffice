// IPC 순서 보장 스트림 버퍼, RFC 8259 스트리밍 접두 JSON 파서, CommonMark 구분자 버퍼, 단일 요청 스트림 세션 관리.

(function (host) {
  "use strict";

  const MAX_LIVE_PARSE_CHARS = 64 * 1024;
  const MAX_JSON_DEPTH = 64;
  const CHANNEL_PREFIX = "__CHANNEL__:";

  /**
   * 인덱스 순서가 섞여 도착할 수 있는 IPC 스트림 청크를 기대 인덱스(`nextIndex`) 순으로 정렬해 전달한다.
   */
  function createStreamChannel(
    internals,
    onmessage,
    reportError = (error) => queueMicrotask(() => { throw error; }),
  ) {
    let nextIndex = 0;
    let endIndex = null;
    let cleanedUp = false;
    const holdQueue = new Map();

    const safeEmit = (payload) => {
      try {
        onmessage(payload);
      } catch (err) {
        reportError(err);
      }
    };

    const channel = {
      id: 0,
      cleanup() {
        if (cleanedUp) return;
        cleanedUp = true;
        holdQueue.clear();
        internals.unregisterCallback?.(channel.id);
      },
      toJSON() {
        return CHANNEL_PREFIX + channel.id;
      },
    };

    channel.id = internals.transformCallback((frame) => {
      if (cleanedUp || !frame || typeof frame.index !== "number" || !Number.isInteger(frame.index) || frame.index < nextIndex) {
        return;
      }
      const idx = frame.index;
      if ("end" in frame) {
        endIndex = idx;
        if (nextIndex === endIndex) channel.cleanup();
        return;
      }
      if (idx === nextIndex) {
        safeEmit(frame.message);
        nextIndex += 1;
        while (holdQueue.has(nextIndex)) {
          const queued = holdQueue.get(nextIndex);
          holdQueue.delete(nextIndex);
          safeEmit(queued);
          nextIndex += 1;
        }
        if (endIndex !== null && nextIndex === endIndex) channel.cleanup();
      } else if (!holdQueue.has(idx)) {
        holdQueue.set(idx, frame.message);
      }
    });

    return channel;
  }

  class PartialJSON extends Error {}
  class MalformedJSON extends Error {}

  const isJsonSpace = (ch) => ch === " " || ch === "\n" || ch === "\r" || ch === "\t";
  const isHexDigit = (ch) => {
    const c = ch.charCodeAt(0);
    return (c >= 48 && c <= 57) || (c >= 65 && c <= 70) || (c >= 97 && c <= 102);
  };

  /**
   * RFC 8259 문법 기반 스트리밍 JSON 접두 리더. 닫히지 않은 문자열·배열·객체·불완전 이스케이프·미완성 지수를
   * 읽을 수 있는 안전한 지점까지만 복원하고, 빈 입력이나 구조 오류는 예외로 알린다.
   */
  function parseJSON(input) {
    if (typeof input !== "string") throw new TypeError(`expecting str, got ${typeof input}`);
    const src = input.trim();
    if (!src) throw new Error(`${input} is empty`);

    const len = src.length;
    let pos = 0;

    const failPartial = (msg) => { throw new PartialJSON(`${msg} at ${pos}`); };
    const failMalformed = (msg) => { throw new MalformedJSON(`${msg} at ${pos}`); };
    const skipWs = () => {
      while (pos < len && isJsonSpace(src[pos])) pos += 1;
    };

    function readString() {
      pos += 1; // opening quote
      let out = "";
      let chunkStart = pos;
      while (pos < len) {
        const ch = src[pos];
        if (ch === '"') {
          out += src.slice(chunkStart, pos);
          pos += 1;
          return out;
        }
        if (ch === "\\") {
          out += src.slice(chunkStart, pos);
          const escPos = pos + 1;
          if (escPos >= len) {
            pos = len;
            return out; // 잘린 후행 백슬래시 제거
          }
          const esc = src[escPos];
          if (esc === "u") {
            if (escPos + 4 >= len) {
              // `\uXXXX`가 덜 왔으면 앞부분만 유지한다.
              for (let k = escPos + 1; k < len; k += 1) {
                if (!isHexDigit(src[k])) failMalformed("Invalid unicode escape");
              }
              pos = len;
              return out;
            }
            const hex = src.slice(escPos + 1, escPos + 5);
            if (![...hex].every(isHexDigit)) failMalformed("Invalid unicode escape");
            out += String.fromCharCode(Number.parseInt(hex, 16));
            pos = escPos + 5;
            chunkStart = pos;
            continue;
          }
          const simple =
            esc === '"' ? '"' :
            esc === "\\" ? "\\" :
            esc === "/" ? "/" :
            esc === "b" ? "\b" :
            esc === "f" ? "\f" :
            esc === "n" ? "\n" :
            esc === "r" ? "\r" :
            esc === "t" ? "\t" :
            null;
          if (simple === null) {
            // 미닫힘 문자열 끝 근처의 불완전 이스케이프는 백슬래시 앞에서 자른다.
            if (!src.includes('"', escPos)) {
              pos = len;
              return out;
            }
            failMalformed(`Invalid escape '\\${esc}'`);
          }
          out += simple;
          pos = escPos + 1;
          chunkStart = pos;
          continue;
        }
        if (ch.charCodeAt(0) < 0x20) failMalformed("Unescaped control char");
        pos += 1;
      }
      out += src.slice(chunkStart, len);
      return out;
    }

    function readLiteral(word, value) {
      const end = Math.min(len, pos + word.length);
      const slice = src.slice(pos, end);
      if (slice === word) {
        pos += word.length;
        return value;
      }
      if (end === len && word.startsWith(slice)) {
        pos = len;
        return value;
      }
      failMalformed(`Unexpected token '${slice}'`);
    }

    function readNumber() {
      const start = pos;
      if (src[pos] === "-") pos += 1;
      while (pos < len && !",]} \n\r\t".includes(src[pos])) pos += 1;
      const raw = src.slice(start, pos);
      if (!raw) failMalformed("Expected number");
      if (raw === "-") {
        if (start === 0 || pos >= len) {
          if (start === 0) failMalformed("Standalone '-'");
          failPartial("Incomplete negative sign");
        }
        failMalformed("Standalone '-'");
      }
      try {
        return JSON.parse(raw);
      } catch (err) {
        const expAt = Math.max(raw.lastIndexOf("e"), raw.lastIndexOf("E"));
        if (expAt > 0) {
          try {
            return JSON.parse(raw.slice(0, expAt));
          } catch {
            failMalformed(String(err));
          }
        }
        if (raw.endsWith(".") && raw.length > 1) {
          try {
            return JSON.parse(raw.slice(0, -1));
          } catch {
            failMalformed(String(err));
          }
        }
        failMalformed(String(err));
      }
    }

    function readObject(depth) {
      if (depth > MAX_JSON_DEPTH) failPartial("Nesting limit");
      pos += 1; // '{'
      const obj = {};
      skipWs();
      while (pos < len && src[pos] !== "}") {
        skipWs();
        if (pos >= len) return obj;
        if (src[pos] !== '"') return obj;
        const key = readString();
        skipWs();
        if (pos >= len || src[pos] !== ":") return obj;
        pos += 1;
        skipWs();
        if (pos >= len) return obj;
        try {
          obj[key] = readValue(depth + 1);
        } catch (err) {
          if (err instanceof PartialJSON || err instanceof MalformedJSON) return obj;
          throw err;
        }
        skipWs();
        if (pos < len && src[pos] === ",") {
          pos += 1;
          skipWs();
        } else if (pos < len && src[pos] !== "}") {
          return obj;
        }
      }
      if (pos < len && src[pos] === "}") pos += 1;
      return obj;
    }

    function readArray(depth) {
      if (depth > MAX_JSON_DEPTH) failPartial("Nesting limit");
      pos += 1; // '['
      const arr = [];
      skipWs();
      while (pos < len && src[pos] !== "]") {
        try {
          arr.push(readValue(depth + 1));
        } catch (err) {
          if (err instanceof PartialJSON || err instanceof MalformedJSON) return arr;
          throw err;
        }
        skipWs();
        if (pos < len && src[pos] === ",") {
          pos += 1;
          skipWs();
        } else if (pos < len && src[pos] !== "]") {
          return arr;
        }
      }
      if (pos < len && src[pos] === "]") pos += 1;
      return arr;
    }

    function readValue(depth) {
      skipWs();
      if (pos >= len) failPartial("Unexpected end of input");
      const ch = src[pos];
      if (ch === '"') return readString();
      if (ch === "{") return readObject(depth);
      if (ch === "[") return readArray(depth);
      if (ch === "n") return readLiteral("null", null);
      if (ch === "t") return readLiteral("true", true);
      if (ch === "f") return readLiteral("false", false);
      return readNumber();
    }

    return readValue(0);
  }

  /**
   * CommonMark / GFM 스트리밍 구분자 완결 버퍼: 강조(`**`), 펜스 코드블록(```` ``` ````), 링크(`[t](url)`),
   * 표 파이프(`|...|`), 목록 접두부가 닫힐 때까지 보류하고, 오탐 길이나 개행 시 즉시 플러시한다.
   */
  const LARGE_DOC_LIMIT = 2500;
  const BOLD_SPAN_RE = /\*\*.*?\*\*/;
  const FENCE_OPEN_RE = /```[^\s]+/;
  const LINK_COMPLETE_RE = /^\[.*?\]\(.*?\)$/;
  const BULLET_RE = /^[*-]\s+.+/;
  const TASK_RE = /^[*-]\s+\[[ xX]\]\s+.+/;
  const ORDERED_RE = /^\d+\.\s+.+/;
  const TAG_RE = /<([A-Za-z][A-Za-z0-9\-_]*)>/;
  const ASCII_DIGIT_RE = /^[0-9]$/;
  const MAX_TENTATIVE_BUFFER = 30;

  class MarkdownJoiner {
    constructor() {
      this.buffer = "";
      this.seenChars = 0;
      this.buffering = false;
      this.inFence = false;
      this.inLargeStream = false;
      this.inTable = false;
    }

    #resetBuf() {
      this.buffer = "";
      this.buffering = false;
    }

    #isTentativeLead(ch) {
      return ch === "*" || ch === "<" || ch === "`" || ch === "|" || ch === "[" || ch === "-" || ASCII_DIGIT_RE.test(ch);
    }

    #isClosedInlineToken() {
      if (BOLD_SPAN_RE.test(this.buffer)) return true;
      if (TAG_RE.test(this.buffer)) return true;
      if (LINK_COMPLETE_RE.test(this.buffer)) return true;
      if (BULLET_RE.test(this.buffer) && this.buffer.includes("[")) return TASK_RE.test(this.buffer);
      return BULLET_RE.test(this.buffer) || ORDERED_RE.test(this.buffer) || TASK_RE.test(this.buffer);
    }

    #abandonedTentative(ch) {
      if (this.buffer.startsWith("[") && this.buffer.includes("http")) return false;
      return ch === "\n" || this.buffer.length > MAX_TENTATIVE_BUFFER;
    }

    flush() {
      const tail = this.buffer;
      this.#resetBuf();
      return tail;
    }

    processText(chunk) {
      let emitted = "";
      for (const ch of chunk) {
        if (this.inFence || this.inTable || this.inLargeStream) {
          this.buffer += ch;
          if (ch === "\n") {
            emitted += this.buffer;
            this.#resetBuf();
          } else if (this.inFence && this.buffer.trimEnd() === "```") {
            this.inFence = false;
            emitted += this.buffer;
            this.#resetBuf();
          } else if (this.inTable && this.buffer.length > 10 && !this.buffer.includes("|")) {
            this.inTable = false;
            emitted += this.buffer;
            this.#resetBuf();
          }
          continue;
        }
        if (this.buffering) {
          this.buffer += ch;
          if (FENCE_OPEN_RE.test(this.buffer)) {
            this.inFence = true;
          } else if (this.buffer.startsWith("|") && this.buffer.endsWith("|")) {
            this.inTable = true;
          } else if (this.seenChars > LARGE_DOC_LIMIT) {
            this.inLargeStream = true;
          } else if (this.#isClosedInlineToken() || this.#abandonedTentative(ch)) {
            emitted += this.buffer;
            this.#resetBuf();
          }
          continue;
        }
        if (this.#isTentativeLead(ch)) {
          this.buffer = ch;
          this.buffering = true;
        } else {
          emitted += ch;
        }
      }
      this.seenChars += chunk.length;
      return emitted;
    }
  }

  const FENCE_OPEN = /^```[A-Za-z]*\s*\n?/;

  /**
   * 모델이 쓴 글 전체(덜 왔을 수 있다)에서 사용자에게 보일 답글을 꺼낸다. 모델은 `{"reply": "...", ...}` JSON으로 답하므로 `reply` 글만 보인다.
   * JSON이 아니면(`{`로 시작하지 않으면) 글 전체가 답글이다. 연산(`operations`)은 여기서 읽지 않는다: 전송이 끝난 뒤 엔진이 검증한 결과만 쓴다.
   */
  function extractReply(raw) {
    if (String(raw ?? "").length > MAX_LIVE_PARSE_CHARS) return null;
    const text = String(raw ?? "").replace(/^\s+/, "").replace(FENCE_OPEN, "");
    if (!text.startsWith("{")) return text;
    try {
      const parsed = parseJSON(text);
      return typeof parsed?.reply === "string" ? parsed.reply : "";
    } catch {
      return "";
    }
  }

  /**
   * 단일 요청의 증분 스트림 조립기. `{ requestId, seq, text }`를 순번대로 받아 누적 텍스트를 갱신하고 `onText(shown)`을 호출한다.
   * 다른 요청 조각이나 비문자열 페이로드는 무시하며, 순번이 어긋나면 스트림을 중단하고 최종 응답(`finish`) 시점의 본문 반영에 맡긴다.
   */
  function createStreamSession({ requestId, onText }) {
    let raw = "";
    let expectedSeq = 0;
    let closed = false;
    let sequenceBroken = false;
    let parseHalted = false;
    let joiner = new MarkdownJoiner();
    let prevReply = "";
    let shown = "";

    const updateVisibleText = () => {
      const reply = extractReply(raw);
      if (reply === null) {
        parseHalted = true;
        return;
      }
      if (!reply.startsWith(prevReply)) {
        // 접두가 달라지면 구분자 버퍼를 초기화해 전체 응답을 다시 출력한다.
        joiner = new MarkdownJoiner();
        shown = joiner.processText(reply);
      } else if (reply.length > prevReply.length) {
        shown += joiner.processText(reply.slice(prevReply.length));
      }
      prevReply = reply;
      onText(shown);
    };

    return {
      /** 순번에 맞는 프레임이면 반영하고 `true`를 반환한다. */
      accept(piece) {
        if (closed || sequenceBroken || parseHalted) return false;
        if (!piece || piece.requestId !== requestId || typeof piece.text !== "string") {
          return false;
        }
        if (piece.seq !== expectedSeq) {
          sequenceBroken = true;
          return false;
        }
        expectedSeq += 1;
        raw += piece.text;
        updateVisibleText();
        return true;
      },
      /** 세션을 닫고 보류 중인 마크다운 조각을 확정한다. */
      finish() {
        if (closed) return shown;
        closed = true;
        shown += joiner.flush();
        return shown;
      },
      get shown() { return shown; },
      get failed() { return sequenceBroken; },
      get done() { return closed; },
    };
  }

  host.__EASYOFFICE_COPILOT_STREAM__ = Object.freeze({
    MAX_LIVE_PARSE_CHARS, CHANNEL_PREFIX, createStreamChannel, parseJSON, PartialJSON, MalformedJSON, MarkdownJoiner, extractReply, createStreamSession,
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
