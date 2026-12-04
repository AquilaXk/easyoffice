(function (host) {
  "use strict";

  // The rules of 대/소문자 바꾸기 (홈 > 글꼴 > Aa: 문장 대/소문자, 소문자로, 대문자로, 각 단어의 첫 글자를 대문자로, 대/소문자 전환), shared by
  // the word processor window (`doc-text-case.js`, PD-440) and the slide window (`slide-text-case.js`, PD-445). It works on plain
  // strings: the caller walks its own text (text nodes, runs) and hands each piece to `convert` with one `state` that carries the
  // position in a sentence and in a word from one piece to the next, so a word split over runs is one word.
  // Reuse (구현 원칙 3단계): (1) no library: the conversion is the standard `String` case API (`toLocaleUpperCase` and
  // `toLocaleLowerCase` with the document language, so the Turkish dotted I and the German sharp s follow the language);
  // (2) the word processor window's code moved here as it was; (3) only the sentence and word rules are new, written after the
  // programs' documented behaviour: the Word program's sentence case capitalizes the first letter after . ! ? and a space (and at
  // the start of a paragraph) and lowercases the others; each word capitalizes the first letter of every word and leaves the rest
  // (the open-source suite's "Capitalize every word" too).
  const LETTER = /\p{L}/u;
  // A word goes on over letters, digits and marks, and over the apostrophe inside "don't".
  const WORD_CHAR = /[\p{L}\p{N}\p{M}]/u;
  const APOSTROPHE = /['’]/u;
  const SENTENCE_END = /[.!?]/;
  // A closing quote or bracket after the full stop keeps the sentence ending open.
  const CLOSERS = /["')\]’”]/;
  // Shift+F3: lowercase becomes each-word-capitalized, then UPPERCASE, then lowercase again.
  const CYCLE = Object.freeze({ title: "upper", upper: "lower" });

  const isUpper = (text, lang) => text === text.toLocaleUpperCase(lang) && text !== text.toLocaleLowerCase(lang);

  // `state` carries the position in a sentence and in a word from one text piece to the next.
  const freshState = () => ({ sentenceStart: true, endMark: false, inWord: false });

  // Where `ch` leaves the sentence and the word: a full stop and a space end a sentence, a letter or a digit starts its words.
  function advance(state, ch) {
    if (SENTENCE_END.test(ch)) state.endMark = true;
    else if (/\s/u.test(ch)) {
      if (state.endMark) state.sentenceStart = true;
      state.endMark = false;
    } else if (!CLOSERS.test(ch)) state.endMark = false;
    if (LETTER.test(ch) || /\p{N}/u.test(ch)) state.sentenceStart = false;
    state.inWord = WORD_CHAR.test(ch) || (APOSTROPHE.test(ch) && state.inWord);
  }

  // `text` in `mode` (sentence, lower, upper, title, toggle), moving `state` past it.
  function convert(mode, text, state, lang) {
    let out = "";
    for (const ch of text) {
      const upper = ch.toLocaleUpperCase(lang);
      const lower = ch.toLocaleLowerCase(lang);
      let next = ch;
      if (mode === "upper") next = upper;
      else if (mode === "lower") next = lower;
      else if (mode === "toggle") next = upper !== ch ? upper : lower;
      else if (mode === "title") next = !state.inWord && LETTER.test(ch) ? upper : ch;
      else if (mode === "sentence" && LETTER.test(ch)) next = state.sentenceStart ? upper : lower;
      out += next;
      advance(state, ch);
    }
    return out;
  }

  // The mode Shift+F3 applies to this text.
  function nextInCycle(text, lang) {
    if (isUpper(text, lang)) return CYCLE.upper;
    const eachWord = convert("title", text.toLocaleLowerCase(lang), freshState(), lang);
    return text === eachWord ? CYCLE.title : "title";
  }

  host.__EASYOFFICE_TEXT_CASE_CORE__ = { freshState, convert, nextInCycle, MODE_NAMES: Object.freeze(["sentence", "lower", "upper", "title", "toggle"]) };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
