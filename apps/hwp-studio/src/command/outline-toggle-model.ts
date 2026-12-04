// EasyOffice: 서식 > 개요 적용/해제 (PD-452), Ctrl+Insert. The official command (help page 개요 적용/해제) switches the paragraph between
// two states each time it runs: with the outline attribute the number of the first level shows and the style is `개요 1`;
// without it the number is gone and the style is the one before, 바탕글. The editor makes an outline paragraph with the styles
// 개요 1 to 개요 7 (their paragraph shape is the outline one), so the command applies one of two styles through the editor's own
// `applyStyle`, which is one undo step and handles a block of paragraphs and table cells.

export interface StyleEntry {
  readonly id: number;
  readonly name: string;
}

export const OUTLINE_STYLE_PATTERN = /^개요\s*(\d)$/u;
const FIRST_LEVEL_PATTERN = /^개요\s*1$/u;
export const PLAIN_STYLE_NAME = '바탕글';

/** What the command does for a paragraph: put the style of the first outline level, or the plain style back. */
export type OutlineTogglePlan = { readonly on: boolean; readonly styleId: number } | { readonly error: string };

/**
 * Plans the switch. `isOutline` is true for a paragraph whose head is the outline one or whose style is 개요 1..7.
 * The plain style is 바탕글 (the style the help page names), or style 0 when the document has no style of that name.
 */
export function planOutlineToggle(styles: readonly StyleEntry[], isOutline: boolean): OutlineTogglePlan {
  if (isOutline) {
    const plain = styles.find((style) => style.name === PLAIN_STYLE_NAME);
    return { on: false, styleId: plain?.id ?? 0 };
  }
  const first = styles.find((style) => FIRST_LEVEL_PATTERN.test(style.name));
  if (!first) return { error: '이 문서에는 개요 1 스타일이 없어 개요를 적용할 수 없습니다.' };
  return { on: true, styleId: first.id };
}

/** True when the style name is one of the seven outline styles. */
export const isOutlineStyleName = (name: string): boolean => OUTLINE_STYLE_PATTERN.test(name);
