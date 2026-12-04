// EasyOffice: 서식 > 개요 번호 모양 (PD-447). The model of the official 개요 번호 모양 dialog (help page 서식-개요 번호 모양): the list of
// shapes (up to seven levels), 시작 번호 방식 (앞 구역의 개요 번호에 이어 / 새 번호로 시작 with the 1수준 시작 번호) and 적용 범위
// (새 구역으로 / 문서 전체 / 현재 구역). The engine calls are the reference editor's own WASM API (rhwp 0.9, MIT): `createNumbering`
// writes the shape as a numbering definition of the document and `setSectionDef({ outlineNumberingId })` points a section at it
// (the SectionDef field of the HWP and HWPX formats); 새 구역으로 first splits the body at the caret with `splitSection`.
// As on the official page, 설정 only changes the shape: the numbers appear on the paragraphs that 서식 > 개요 적용/해제 made outline paragraphs.
// The 사용자 정의 button (개요 번호 사용자 정의 모양) and the per-level character shape are not here.

/** The number shape codes of the numbering definition (HWP table 43), the ones the shapes below use. */
const FORMAT = { digit: 0, circled: 1, romanUpper: 2, alphaLower: 5, hangul: 8, hanja: 7, alphaUpper: 4 } as const;

export interface OutlineShape {
  readonly id: string;
  readonly label: string;
  /** The level formats (`^1`..`^7` stand for the numbers of the levels), one per level. */
  readonly levelFormats: readonly string[];
  readonly numberFormats: readonly number[];
}

const same = (format: number): number[] => Array(7).fill(format);

export const OUTLINE_SHAPES: readonly OutlineShape[] = [
  {
    id: 'digit-hangul',
    label: '1. 가. 1) 가) (1) (가) ①',
    levelFormats: ['^1.', '^2.', '^3)', '^4)', '(^5)', '(^6)', '^7'],
    numberFormats: [FORMAT.digit, FORMAT.hangul, FORMAT.digit, FORMAT.hangul, FORMAT.digit, FORMAT.hangul, FORMAT.circled],
  },
  {
    id: 'decimal-path',
    label: '1. 1.1 1.1.1 1.1.1.1',
    levelFormats: ['^1.', '^1.^2', '^1.^2.^3', '^1.^2.^3.^4', '^1.^2.^3.^4.^5', '^1.^2.^3.^4.^5.^6', '^1.^2.^3.^4.^5.^6.^7'],
    numberFormats: same(FORMAT.digit),
  },
  {
    id: 'roman-alpha',
    label: 'I. A. 1. a. (1) (a) ①',
    levelFormats: ['^1.', '^2.', '^3.', '^4.', '(^5)', '(^6)', '^7'],
    numberFormats: [FORMAT.romanUpper, FORMAT.alphaUpper, FORMAT.digit, FORMAT.alphaLower, FORMAT.digit, FORMAT.alphaLower, FORMAT.circled],
  },
  {
    id: 'chapter-section',
    label: '제1장 제1절 1. 가. 1) 가)',
    levelFormats: ['제^1장', '제^2절', '^3.', '^4.', '^5)', '^6)', '(^7)'],
    numberFormats: [FORMAT.digit, FORMAT.digit, FORMAT.digit, FORMAT.hangul, FORMAT.digit, FORMAT.hangul, FORMAT.digit],
  },
  {
    id: 'hanja',
    label: '一, 二, 三, …',
    levelFormats: ['^1.', '^2.', '^3.', '^4.', '^5.', '^6.', '^7.'],
    numberFormats: same(FORMAT.hanja),
  },
  {
    id: 'circled',
    label: '①, ②, ③, …',
    levelFormats: ['^1', '^2', '^3', '^4', '^5', '^6', '^7'],
    numberFormats: same(FORMAT.circled),
  },
];

export type OutlineScope = 'new-section' | 'whole-document' | 'current-section';

export interface OutlineChoice {
  readonly shape: string;
  readonly scope: OutlineScope;
  /** True for 새 번호로 시작 (the start number below); false for 앞 구역의 개요 번호에 이어. */
  readonly restart: boolean;
  readonly startNumber: number;
}

export const OUTLINE_START_MAX = 999;

/** The engine calls the apply uses (the vendored rhwp WebAssembly document). */
export interface OutlineEngine {
  createNumbering(json: string): number;
  setSectionDef(section: number, json: string): string;
  splitSection(section: number, paragraph: number, charOffset: number): string;
  getSectionCount(): number;
}

export interface OutlineCaret {
  readonly sectionIndex: number;
  readonly paragraphIndex: number;
  readonly charOffset: number;
}

export const findOutlineShape = (id: string): OutlineShape | undefined => OUTLINE_SHAPES.find((shape) => shape.id === id);

/** The JSON `createNumbering` takes, for a shape and the 1수준 시작 번호. */
export function numberingJson(shape: OutlineShape, startNumber: number): string {
  return JSON.stringify({ levelFormats: shape.levelFormats, numberFormats: shape.numberFormats, startNumber });
}

/**
 * Makes the shape the outline shape of the sections the scope names. Returns the sections that got it.
 * Throws for an unknown shape, a start number out of 1..999 or an engine refusal; nothing is written before the checks.
 */
export function applyOutlineShape(engine: OutlineEngine, caret: OutlineCaret, choice: OutlineChoice): number[] {
  const shape = findOutlineShape(choice.shape);
  if (!shape) throw new Error('개요 번호 모양을 고르세요');
  const start = choice.restart ? choice.startNumber : 1;
  if (!Number.isInteger(start) || start < 1 || start > OUTLINE_START_MAX) throw new Error('1수준 시작 번호는 1에서 999까지입니다');
  const id = engine.createNumbering(numberingJson(shape, start));
  if (!(id > 0)) throw new Error('개요 번호 정의를 만들지 못했습니다');
  let sections: number[];
  if (choice.scope === 'new-section') {
    const split = JSON.parse(engine.splitSection(caret.sectionIndex, caret.paragraphIndex, caret.charOffset)) as { ok?: boolean; section?: number };
    if (split.ok !== true || typeof split.section !== 'number') throw new Error('새 구역을 만들지 못했습니다');
    sections = [split.section];
  } else if (choice.scope === 'whole-document') {
    sections = Array.from({ length: engine.getSectionCount() }, (_, index) => index);
  } else {
    sections = [caret.sectionIndex];
  }
  for (const section of sections) {
    const result = JSON.parse(engine.setSectionDef(section, JSON.stringify({ outlineNumberingId: id }))) as { ok?: boolean };
    if (result.ok !== true) throw new Error('개요 번호 모양을 구역에 적용하지 못했습니다');
  }
  return sections;
}
