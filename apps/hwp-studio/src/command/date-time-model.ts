// EasyOffice: 입력 > 날짜/시간/파일 이름 (PD-447). The model of the three official commands 날짜/시간 문자열 (Ctrl+K,D),
// 날짜/시간 코드 (Ctrl+K,C) and 날짜/시간 형식 (Ctrl+K,F): the country list and the base formats of the 날짜/시간 형식
// dialog (국가 선택 한국·미국·일본·중국·대만, 기본 형식), the writer of a format string for a date, and the refresh of the
// date codes when a document is opened (the engine keeps the text of a `%dte` field as it was saved; the official 한글 writes
// it again at open). The engine side is the local rhwp patch `insertDateField` / `setCodeFieldTexts` (PD-447, PD-452).
//
// The format string is the field's command. The pinned rhwp checkout has no date field made by the official program, so
// the grammar below is ours (yyyy yy MMMM MM M dddd ddd dd d HH H hh h mm m ss s tt, 'quoted text', anything else literal).
// The refresh only rewrites a code whose command is one of the base formats below; a command of another program is
// left as saved.

export interface DateCountry {
  readonly id: string;
  readonly label: string;
  readonly formats: readonly string[];
  /** Formats of an older list: still recognised (refresh at open), no longer offered. */
  readonly legacyFormats?: readonly string[];
  readonly weekdays: readonly string[];
  readonly weekdaysShort: readonly string[];
  readonly months?: readonly string[];
  readonly meridiem: readonly [string, string];
}

export const DATE_COUNTRIES: readonly DateCountry[] = [
  {
    id: 'ko',
    label: '한국',
    // The 15 base formats of the official help page 날짜/시간 형식 (PD-459, 2026-12-05), in its order.
    formats: [
      'yyyy년 MM월 dd일',
      'yyyy년 MM월 dd일 (ddd)',
      'yy년 MM월 dd일',
      'yyyy. MM. dd.',
      'yy/MM/dd',
      'yy-MM-dd tt h:mm',
      'yy-MM-dd h:mm P.M',
      'yyyy年 MM月 dd日',
      'yyyy年 MM月 dd日 (dddZ)',
      'yyyy年 MM月 dd日 (dddJ)',
      'yy年 MM月 dd日',
      'yyyy년 MM월 dd일 dddd',
      'yyyy-MM-dd',
      'HH:mm',
      'tt h:mm',
    ],
    // The list before PD-459. A code saved with one of these keeps being refreshed when the document is opened.
    legacyFormats: [
      'yyyy년 M월 d일',
      'yyyy년 M월 d일 dddd',
      'yy년 M월 d일',
      'yyyy. M. d.',
      'yyyy/MM/dd',
      'yyyy-MM-dd HH:mm',
      'yyyy년 M월 d일 tt h시 m분',
      'yyyy年 M月 d日',
    ],
    weekdays: ['일요일', '월요일', '화요일', '수요일', '목요일', '금요일', '토요일'],
    weekdaysShort: ['일', '월', '화', '수', '목', '금', '토'],
    meridiem: ['오전', '오후'],
  },
  {
    id: 'en',
    label: '미국',
    formats: ['M/d/yyyy', 'MM/dd/yyyy', 'MMMM d, yyyy', 'dddd, MMMM d, yyyy', 'yyyy.MM.dd', 'M/d/yyyy h:mm tt'],
    weekdays: ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'],
    weekdaysShort: ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'],
    months: [
      'January', 'February', 'March', 'April', 'May', 'June',
      'July', 'August', 'September', 'October', 'November', 'December',
    ],
    meridiem: ['AM', 'PM'],
  },
  {
    id: 'ja',
    label: '일본',
    formats: ['yyyy年M月d日', 'yyyy年M月d日 (ddd)', 'yyyy年M月d日 dddd', 'yyyy年MM月dd日 HH:mm'],
    weekdays: ['日曜日', '月曜日', '火曜日', '水曜日', '木曜日', '金曜日', '土曜日'],
    weekdaysShort: ['日', '月', '火', '水', '木', '金', '土'],
    meridiem: ['午前', '午後'],
  },
  {
    id: 'zh',
    label: '중국',
    formats: ['yyyy年MM月dd日', 'yyyy年MM月dd日 dddd', 'yyyy-M-d', 'yyyy年M月d日 tt h:mm'],
    weekdays: ['星期日', '星期一', '星期二', '星期三', '星期四', '星期五', '星期六'],
    weekdaysShort: ['日', '一', '二', '三', '四', '五', '六'],
    meridiem: ['上午', '下午'],
  },
  {
    id: 'tw',
    label: '대만',
    formats: ['yyyy年MM月dd日 (ddd)', 'yyyy/MM/dd dddd', 'yyyy/M/d', 'yyyy/M/d tt h:mm'],
    weekdays: ['週日', '週一', '週二', '週三', '週四', '週五', '週六'],
    weekdaysShort: ['日', '一', '二', '三', '四', '五', '六'],
    meridiem: ['上午', '下午'],
  },
];

export const DEFAULT_COUNTRY_ID = 'ko';
export const DEFAULT_DATE_FORMAT = 'yyyy년 MM월 dd일 dddd';

/** The longest format string, in characters. The engine refuses a longer command too (128). */
export const DATE_FORMAT_MAX_CHARS = 64;
/** The longest text one format can write, in characters. The engine refuses a longer field text (256). */
export const DATE_TEXT_MAX_CHARS = 128;

// `dddZ` and `dddJ` write the short weekday in Chinese and Japanese characters whatever the country is (the official 한국
// list has both); `P.M` writes A.M or P.M.
const TOKEN = /yyyy|yy|MMMM|MM|M|dddd|dddZ|dddJ|ddd|dd|d|HH|H|hh|h|mm|m|ss|s|tt|P\.M|'[^']*'|[\s\S]/gu;
const WEEKDAYS_SHORT_ZH = ['日', '一', '二', '三', '四', '五', '六'];
const WEEKDAYS_SHORT_JA = ['日', '月', '火', '水', '木', '金', '土'];
const hasControlCharacter = (text: string): boolean => /\p{Cc}/u.test(text);

export function findCountry(id: string): DateCountry {
  return DATE_COUNTRIES.find((country) => country.id === id) ?? DATE_COUNTRIES[0];
}

/** The country whose list holds the format (the first one; an older list counts too), or null when no list does. */
export function countryOfFormat(format: string): DateCountry | null {
  return DATE_COUNTRIES.find((country) => country.formats.includes(format) || country.legacyFormats?.includes(format)) ?? null;
}

/** A format string the dialog or a stored choice may hand over: a base format of one of the lists. */
export function isBaseDateFormat(format: unknown): format is string {
  return typeof format === 'string' && format.length <= DATE_FORMAT_MAX_CHARS && countryOfFormat(format) !== null;
}

const pad = (value: number, width: number): string => String(value).padStart(width, '0');

/** Writes `date` in `format` with the names of `country`. Throws for a format that is empty, too long or has a control character. */
export function formatDateTime(format: string, date: Date, country: DateCountry = countryOfFormat(format) ?? DATE_COUNTRIES[0]): string {
  if (typeof format !== 'string' || format === '' || format.length > DATE_FORMAT_MAX_CHARS || hasControlCharacter(format)) {
    throw new Error('날짜/시간 형식이 올바르지 않습니다');
  }
  const hour12 = date.getHours() % 12 === 0 ? 12 : date.getHours() % 12;
  const parts: Record<string, string> = {
    yyyy: pad(date.getFullYear(), 4),
    yy: pad(date.getFullYear() % 100, 2),
    MMMM: country.months?.[date.getMonth()] ?? String(date.getMonth() + 1),
    MM: pad(date.getMonth() + 1, 2),
    M: String(date.getMonth() + 1),
    dddd: country.weekdays[date.getDay()],
    ddd: country.weekdaysShort[date.getDay()],
    dddZ: WEEKDAYS_SHORT_ZH[date.getDay()],
    dddJ: WEEKDAYS_SHORT_JA[date.getDay()],
    dd: pad(date.getDate(), 2),
    d: String(date.getDate()),
    HH: pad(date.getHours(), 2),
    H: String(date.getHours()),
    hh: pad(hour12, 2),
    h: String(hour12),
    mm: pad(date.getMinutes(), 2),
    m: String(date.getMinutes()),
    ss: pad(date.getSeconds(), 2),
    s: String(date.getSeconds()),
    tt: country.meridiem[date.getHours() < 12 ? 0 : 1],
    'P.M': date.getHours() < 12 ? 'A.M' : 'P.M',
  };
  let text = '';
  for (const token of format.match(TOKEN) ?? []) {
    text += token.length > 1 && token.startsWith("'") ? token.slice(1, -1) : parts[token] ?? token;
    if (text.length > DATE_TEXT_MAX_CHARS) throw new Error('날짜/시간 글이 너무 깁니다');
  }
  return text;
}

/** The most date codes the refresh at open rewrites; the ones after them are left as saved. */
export const DATE_REFRESH_MAX = 256;

/** What the engine's `getFieldList` says of a field that the refresh reads. */
interface FieldListEntry {
  readonly fieldType?: unknown;
  readonly cellField?: unknown;
  readonly command?: unknown;
  readonly value?: unknown;
}

/** The command of a file name code that shows the file name only (the path is not known to the editor). */
export const FILE_NAME_COMMAND = '$F';
/** The longest file name text the engine takes in a code (in characters). */
export const FILE_NAME_TEXT_MAX_CHARS = 256;

/** The two engine calls the refresh uses (the vendored rhwp WebAssembly document). */
export interface CodeFieldEngine {
  getFieldList(): string;
  setCodeFieldTexts(pairsJson: string): string;
}

/**
 * Writes the text of every date code and file name code of the document again, for `now` and for the name of the open
 * file (the official 한글 does it when a document is opened and when it is saved under another name). A date code is
 * rewritten only when its command is one of the base formats, a file name code only when its command is `$F`; the codes
 * of another program are left as saved. Returns how many codes changed.
 */
export function refreshCodeFields(engine: CodeFieldEngine, now: Date = new Date(), fileName = ''): number {
  let fields: FieldListEntry[];
  try {
    fields = JSON.parse(engine.getFieldList()) as FieldListEntry[];
  } catch {
    return 0;
  }
  const rewrites: [number, string][] = [];
  const nameFits = fileName !== '' && [...fileName].length <= FILE_NAME_TEXT_MAX_CHARS && !hasControlCharacter(fileName);
  fields.forEach((field, index) => {
    if (rewrites.length >= DATE_REFRESH_MAX || field.cellField === true) return;
    let text: string;
    if (field.fieldType === 'date' && isBaseDateFormat(field.command)) text = formatDateTime(field.command, now);
    else if (field.fieldType === 'path' && field.command === FILE_NAME_COMMAND && nameFits) text = fileName;
    else return;
    // The codes after the bound keep the text they were saved with: a document made of thousands of them must not slow the open.
    if (text !== field.value) rewrites.push([index, text]);
  });
  if (rewrites.length === 0) return 0;
  try {
    // One engine call for all of them: the engine reads the fields once and draws each paragraph and section once.
    return (JSON.parse(engine.setCodeFieldTexts(JSON.stringify(rewrites))) as { changed?: number }).changed ?? 0;
  } catch (err) {
    console.warn('[date-time] 날짜/시간·파일 이름 코드 갱신 실패:', err);
    return 0;
  }
}

/** The choice of the 날짜/시간 형식 dialog: the country and the base format that 날짜/시간 문자열 and 날짜/시간 코드 write. */
export interface DateFormatChoice {
  readonly country: string;
  readonly format: string;
}

export const DEFAULT_DATE_CHOICE: DateFormatChoice = { country: DEFAULT_COUNTRY_ID, format: DEFAULT_DATE_FORMAT };
export const DATE_CHOICE_STORAGE_KEY = 'date-time-format';

/** The stored choice when it is a country with one of its own base formats; otherwise the default. */
export function readDateChoice(storage: Pick<Storage, 'getItem'> | null = browserStorage()): DateFormatChoice {
  try {
    const stored = JSON.parse(storage?.getItem(DATE_CHOICE_STORAGE_KEY) ?? 'null') as Partial<DateFormatChoice> | null;
    if (stored && typeof stored.country === 'string' && typeof stored.format === 'string') {
      const country = DATE_COUNTRIES.find((candidate) => candidate.id === stored.country);
      if (country?.formats.includes(stored.format)) return { country: country.id, format: stored.format };
    }
  } catch {
    // An unreadable store means the default.
  }
  return DEFAULT_DATE_CHOICE;
}

export function writeDateChoice(choice: DateFormatChoice, storage: Pick<Storage, 'setItem'> | null = browserStorage()): void {
  try {
    storage?.setItem(DATE_CHOICE_STORAGE_KEY, JSON.stringify(choice));
  } catch {
    // Keep the window usable when storage is unavailable.
  }
}

function browserStorage(): Storage | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage;
  } catch {
    return null;
  }
}
