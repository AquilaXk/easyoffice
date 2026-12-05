// EasyOffice: 입력 > 글자 겹치기 (PD-452). The model of the official dialog (help pages 글자 겹치기, 일반 겹치기, 원 문자 겹치기):
// 겹쳐 쓸 글자 (up to nine, no blank), 겹치기 종류 (글자끼리 겹치기, or 모양과 겹치기 with 원 문자, 반전된 원 문자, 사각형 문자,
// 반전된 사각형 문자 and 기타 문자), 모양 안에 글자 겹치기 and 글자 크기 조절. The engine call is the reference editor's own WASM
// `insertCharOverlap` (rhwp 0.9, MIT; the control is `tcps` of the HWP format and `compose` of HWPX): its `shape` is the border
// type of the control, `innerSize` the signed steps of 10% (the engine takes -8..5 with the local patch of PD-459), `overlap` the 'characters on top of each other'
// flag of the control.

export const OVERLAP_MAX_CHARS = 9;

export type OverlapKind = 'letters' | 'shape';

/** The shapes the dialog names, with the border type of the control. */
export const OVERLAP_SHAPES: readonly { readonly code: number; readonly label: string }[] = [
  { code: 1, label: '원 문자' },
  { code: 2, label: '반전된 원 문자' },
  { code: 3, label: '사각형 문자' },
  { code: 4, label: '반전된 사각형 문자' },
];

/** What 기타 문자 offers: the other border types of the control (the engine's 5 to 10). */
export const OVERLAP_OTHER_SHAPES: readonly { readonly code: number; readonly label: string }[] = [
  { code: 5, label: '삼각형' },
  { code: 6, label: '반전된 삼각형' },
  { code: 7, label: '해' },
  { code: 8, label: '마름모' },
  { code: 9, label: '반전된 마름모' },
  { code: 10, label: '둥근 사각형' },
];

/** The sizes of 글자 크기 조절 (the official 50%~150%, five steps each way): 100% is the size of the text, a step is 10%. */
export const OVERLAP_SIZE_PERCENTS: readonly number[] = [50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150];

export interface OverlapChoice {
  readonly text: string;
  readonly kind: OverlapKind;
  /** The border type of 모양과 겹치기 (1..10). */
  readonly shape: number;
  /** The check item 모양 안에 글자 겹치기. */
  readonly overlapInside: boolean;
  readonly sizePercent: number;
}

/** The text without the blanks the dialog does not take. */
export const cleanOverlapText = (raw: string): string => raw.replace(/\s+/gu, '');

/** The JSON `insertCharOverlap` takes. Throws for text of no or more than nine characters, an unknown shape or size. */
export function overlapJson(choice: OverlapChoice): string {
  const text = cleanOverlapText(choice.text);
  const count = [...text].length;
  if (count < 1 || count > OVERLAP_MAX_CHARS) throw new Error('겹쳐 쓸 글자는 한 글자에서 아홉 글자까지입니다');
  if (/\p{Cc}/u.test(text)) throw new Error('겹쳐 쓸 글자에 제어 문자가 있습니다');
  if (choice.kind === 'letters') return JSON.stringify({ text, shape: 0, innerSize: 0, overlap: true });
  const shapes = [...OVERLAP_SHAPES, ...OVERLAP_OTHER_SHAPES];
  if (!shapes.some((shape) => shape.code === choice.shape)) throw new Error('겹치기 모양이 올바르지 않습니다');
  if (!OVERLAP_SIZE_PERCENTS.includes(choice.sizePercent)) throw new Error('글자 크기 조절이 올바르지 않습니다');
  return JSON.stringify({ text, shape: choice.shape, innerSize: (choice.sizePercent - 100) / 10, overlap: choice.overlapInside });
}

/** The engine's calls (the vendored rhwp WebAssembly document): the body, and a cell or text box by the path of the caret. */
export interface OverlapEngine {
  insertCharOverlap(section: number, paragraph: number, charOffset: number, json: string): string;
  insertCharOverlapByPath(section: number, parentParagraph: number, pathJson: string, charOffset: number, json: string): string;
}

export interface OverlapCaret {
  readonly sectionIndex: number;
  readonly paragraphIndex: number;
  readonly charOffset: number;
  readonly parentParaIndex?: number;
  readonly cellPath?: readonly { readonly controlIndex: number; readonly cellIndex: number; readonly cellParaIndex: number }[];
}

/** Puts the overlap at the caret (the body, or a first level cell or text box). Throws when the engine refuses. */
export function insertOverlapAtCaret(engine: OverlapEngine, caret: OverlapCaret, choice: OverlapChoice): void {
  const json = overlapJson(choice);
  const inCell = caret.parentParaIndex !== undefined;
  if (inCell && (caret.cellPath?.length ?? 0) !== 1) throw new Error('표 안의 표에는 글자 겹치기를 넣을 수 없습니다');
  const raw = inCell
    ? engine.insertCharOverlapByPath(caret.sectionIndex, caret.parentParaIndex!, JSON.stringify(caret.cellPath), caret.charOffset, json)
    : engine.insertCharOverlap(caret.sectionIndex, caret.paragraphIndex, caret.charOffset, json);
  if ((JSON.parse(raw) as { ok?: boolean }).ok !== true) throw new Error('글자 겹치기를 넣지 못했습니다');
}
