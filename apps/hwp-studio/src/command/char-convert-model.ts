// EasyOffice: 편집 > 글자 바꾸기 (PD-452). The text conversions of three official dialogs (help pages 대문자/소문자 바꾸기, 전각/반각 바꾸기,
// 일어 바꾸기). Every function keeps the number of characters, so a block can be written back over itself and the character
// shapes of the text stay where they are. The characters of any other script are left as they are.
//
//  - 대문자/소문자 바꾸기: 모두 대문자로, 모두 소문자로, 대소문자 서로 바꿈, 단어 첫 글자만 대문자로, 문장 첫 글자를 대문자로,
//    문장 첫 글자만 대문자로 (English letters A-Z only; other letters, such as German or French ones, are not touched).
//  - 전각/반각 바꾸기: 모두 반각으로 / 모두 전각으로 for 숫자, 영문자, 기호, (일어) 가타카나, 한글 자모. Only the characters that
//    have both forms in one character each; a voiced katakana such as ガ (two half-width characters) is left as it is.
//  - 일어 바꾸기: 히라가나를 가타카나로 / 가타카나를 히라가나로 (full-width kana only, as the help page says).
// 한자로 바꾸기, 한글로 바꾸기 and 간체/번체 바꾸기 need a dictionary or conversion table that is not part of this build.

export type CaseMode = 'upper' | 'lower' | 'swap' | 'word-first' | 'sentence-first' | 'sentence-first-only';

export const CASE_MODES: readonly (readonly [CaseMode, string])[] = [
  ['upper', '모두 대문자로'],
  ['lower', '모두 소문자로'],
  ['swap', '대소문자 서로 바꿈'],
  ['word-first', '단어 첫 글자만 대문자로'],
  ['sentence-first', '문장 첫 글자를 대문자로'],
  ['sentence-first-only', '문장 첫 글자만 대문자로'],
];

/** The most paragraphs and characters a block may hold; a larger block is refused. */
export const CONVERT_MAX_PARAGRAPHS = 5000;
export const CONVERT_MAX_CHARS = 2_000_000;

const isUpper = (c: string): boolean => c >= 'A' && c <= 'Z';
const isLower = (c: string): boolean => c >= 'a' && c <= 'z';
const isLetter = (c: string): boolean => isUpper(c) || isLower(c);
const upper = (c: string): string => (isLower(c) ? String.fromCharCode(c.charCodeAt(0) - 32) : c);
const lower = (c: string): string => (isUpper(c) ? String.fromCharCode(c.charCodeAt(0) + 32) : c);

/** Characters after which the first letter of a sentence may still come: blanks and opening quotes and brackets. */
const OPENERS = new Set(['"', "'", '(', '[', '{', '“', '‘', '「', '『']);

export function convertCase(text: string, mode: CaseMode): string {
  const chars = [...text];
  switch (mode) {
    case 'upper': return chars.map(upper).join('');
    case 'lower': return chars.map(lower).join('');
    case 'swap': return chars.map((c) => (isUpper(c) ? lower(c) : upper(c))).join('');
    case 'word-first': {
      let inWord = false;
      return chars.map((c) => {
        if (!isLetter(c)) { inWord = false; return c; }
        const out = inWord ? lower(c) : upper(c);
        inWord = true;
        return out;
      }).join('');
    }
    default: {
      const only = mode === 'sentence-first-only';
      let atStart = true;
      let ended = false;
      return chars.map((c) => {
        if (/\s/u.test(c)) {
          if (ended) atStart = true;
          ended = false;
          return c;
        }
        ended = c === '.' || c === '!' || c === '?';
        if (atStart && isLetter(c)) { atStart = false; return upper(c); }
        if (atStart && OPENERS.has(c)) return c;
        atStart = false;
        return only ? lower(c) : c;
      }).join('');
    }
  }
}

export type WidthDirection = 'half' | 'full';
export interface WidthTargets {
  readonly digits: boolean;
  readonly letters: boolean;
  readonly symbols: boolean;
  readonly katakana: boolean;
  readonly jamo: boolean;
}

export const WIDTH_TARGETS: readonly (readonly [keyof WidthTargets, string])[] = [
  ['digits', '숫자'],
  ['letters', '영문자'],
  ['symbols', '기호'],
  ['katakana', '(일어) 가타카나'],
  ['jamo', '한글 자모'],
];

const FULLWIDTH_OFFSET = 0xfee0;
const SYMBOL_PAIRS: readonly (readonly [string, string])[] = [
  ['¢', '￠'], ['£', '￡'], ['¬', '￢'], ['¯', '￣'], ['¦', '￤'], ['¥', '￥'], ['₩', '￦'], [' ', '　'],
];

/** half-width -> full-width for the characters a target stands for; built once. */
const HALF_TO_FULL: ReadonlyMap<keyof WidthTargets, ReadonlyMap<string, string>> = (() => {
  const maps = new Map<keyof WidthTargets, Map<string, string>>();
  const add = (key: keyof WidthTargets, half: string, full: string) => {
    if (!maps.has(key)) maps.set(key, new Map());
    maps.get(key)!.set(half, full);
  };
  for (let code = 0x21; code <= 0x7e; code += 1) {
    const half = String.fromCharCode(code);
    const full = String.fromCharCode(code + FULLWIDTH_OFFSET);
    const key = half >= '0' && half <= '9' ? 'digits' : isLetter(half) ? 'letters' : 'symbols';
    add(key, half, full);
  }
  for (const [half, full] of SYMBOL_PAIRS) add('symbols', half, full);
  // Half-width katakana and the marks around it (U+FF61..FF9F), and half-width hangul letters (U+FFA0..FFDC): one character each way.
  for (let code = 0xff61; code <= 0xff9f; code += 1) {
    const half = String.fromCharCode(code);
    const full = code === 0xff9e ? '゛' : code === 0xff9f ? '゜' : half.normalize('NFKC');
    if (full !== half && [...full].length === 1) add('katakana', half, full);
  }
  // The halfwidth letters in order are the compatibility jamo U+3131..3163 (the Unicode block order; NFKC would give the
  // conjoining jamo instead, which are not the letters of the text).
  let jamo = 0x3131;
  for (const [from, to] of [[0xffa1, 0xffbe], [0xffc2, 0xffc7], [0xffca, 0xffcf], [0xffd2, 0xffd7], [0xffda, 0xffdc]] as const) {
    for (let code = from; code <= to; code += 1, jamo += 1) add('jamo', String.fromCharCode(code), String.fromCharCode(jamo));
  }
  return maps;
})();

const FULL_TO_HALF: ReadonlyMap<keyof WidthTargets, ReadonlyMap<string, string>> = new Map(
  [...HALF_TO_FULL].map(([key, map]) => [key, new Map([...map].map(([half, full]) => [full, half]))]),
);

/** 전각/반각 바꾸기 for the targets that are on. */
export function convertWidth(text: string, direction: WidthDirection, targets: WidthTargets): string {
  const tables = direction === 'full' ? HALF_TO_FULL : FULL_TO_HALF;
  const active = (Object.keys(targets) as (keyof WidthTargets)[]).filter((key) => targets[key]).map((key) => tables.get(key)!);
  if (active.length === 0) return text;
  return [...text].map((c) => {
    for (const table of active) {
      const out = table.get(c);
      if (out !== undefined) return out;
    }
    return c;
  }).join('');
}

export type KanaDirection = 'to-katakana' | 'to-hiragana';

export const KANA_DIRECTIONS: readonly (readonly [KanaDirection, string])[] = [
  ['to-katakana', '히라가나를 가타카나로'],
  ['to-hiragana', '가타카나를 히라가나로'],
];

const KANA_SHIFT = 0x60;

/** 일어 바꾸기: full-width hiragana <-> katakana (U+3041..3096, U+309D..309E <-> U+30A1..30F6, U+30FD..30FE). */
export function convertKana(text: string, direction: KanaDirection): string {
  return [...text].map((c) => {
    const code = c.codePointAt(0)!;
    if (direction === 'to-katakana') {
      return (code >= 0x3041 && code <= 0x3096) || code === 0x309d || code === 0x309e ? String.fromCodePoint(code + KANA_SHIFT) : c;
    }
    return (code >= 0x30a1 && code <= 0x30f6) || code === 0x30fd || code === 0x30fe ? String.fromCodePoint(code - KANA_SHIFT) : c;
  }).join('');
}

/** One paragraph's part of the block: where it starts and its text. */
export interface BlockSlice {
  readonly paragraph: number;
  readonly start: number;
  readonly text: string;
}

/** The slices whose text a conversion changed, with the new text; the block is refused above the bounds. */
export function convertSlices(slices: readonly BlockSlice[], convert: (text: string) => string): { slice: BlockSlice; text: string }[] {
  if (slices.length > CONVERT_MAX_PARAGRAPHS) throw new Error(`한 번에 ${CONVERT_MAX_PARAGRAPHS}문단까지 바꿀 수 있습니다`);
  let total = 0;
  const changed: { slice: BlockSlice; text: string }[] = [];
  for (const slice of slices) {
    total += slice.text.length;
    if (total > CONVERT_MAX_CHARS) throw new Error(`한 번에 ${CONVERT_MAX_CHARS}자까지 바꿀 수 있습니다`);
    const text = convert(slice.text);
    if (text !== slice.text) {
      if ([...text].length !== [...slice.text].length) throw new Error('글자 수가 달라지는 바꾸기는 할 수 없습니다');
      changed.push({ slice, text });
    }
  }
  return changed;
}
