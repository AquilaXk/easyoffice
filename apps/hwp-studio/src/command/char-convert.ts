// EasyOffice: 편집 > 글자 바꾸기 (PD-452): 대문자/소문자 바꾸기, 전각/반각 바꾸기, 일어 바꾸기. The three official dialogs (help pages of 글자 바꾸기)
// each have their options and the button 바꾸기, and work on a block (without one the command is off, as the help page says). The
// conversions are char-convert-model.ts; here the block is read from the editor's selection, the new text is written back over the
// same characters with the engine's `convertParagraphChars` (local rhwp patch: the characters change in place, so controls, fields,
// tabs and character shapes stay where they are) and the whole is one undo step.
// The block is the text of one or more body paragraphs, or of one table cell or text box. Not in a header, footer or footnote.
import { ModalDialog } from '@/ui/dialog';
import { showToast } from '@/ui/toast';
import type { CommandDef, CommandServices } from '@/command/types';
import type { InputHandler } from '@/engine/input-handler';
import type { WasmBridge } from '@/core/wasm-bridge';
import {
  CASE_MODES,
  CONVERT_MAX_PARAGRAPHS,
  KANA_DIRECTIONS,
  WIDTH_TARGETS,
  convertCase,
  convertKana,
  convertSlices,
  convertWidth,
  type BlockSlice,
  type CaseMode,
  type KanaDirection,
  type WidthDirection,
  type WidthTargets,
} from './char-convert-model.ts';

export const CHANGE_CASE_COMMAND_ID = 'edit:change-case';
export const CHANGE_WIDTH_COMMAND_ID = 'edit:change-width';
export const CHANGE_KANA_COMMAND_ID = 'edit:change-japanese';

const NEED_BLOCK = '바꿀 대상을 블록으로 지정하세요.';

/** The block: paragraphs of the body, or of one table cell or text box (the cell is named by its control and index). */
export type ConvertBlock =
  | { readonly kind: 'body'; readonly section: number; readonly slices: readonly BlockSlice[] }
  | { readonly kind: 'cell'; readonly section: number; readonly parentPara: number; readonly control: number; readonly cell: number; readonly textbox: boolean; readonly slices: readonly BlockSlice[] };

interface ConvertEngine {
  convertParagraphChars(requestsJson: string): string;
}

/** The block of the editor's selection with the text of each paragraph's part, or the reason there is none. */
export function readConvertBlock(ih: InputHandler, wasm: WasmBridge): ConvertBlock | string {
  // A header, footer or footnote has a caret space of its own; its selection is not a run of body paragraphs.
  if (ih.isInSeparateCaretSpace() || ih.isInCellSelectionMode() || !ih.hasSelection()) return NEED_BLOCK;
  const selection = ih.getSelection();
  if (!selection) return NEED_BLOCK;
  const { start, end } = selection;
  const bodyBlock = start.parentParaIndex === undefined && end.parentParaIndex === undefined;
  const cellBlock = !bodyBlock && start.parentParaIndex !== undefined && start.parentParaIndex === end.parentParaIndex
    && start.controlIndex === end.controlIndex && start.cellIndex === end.cellIndex
    && (start.cellPath?.length ?? 1) <= 1 && (end.cellPath?.length ?? 1) <= 1;
  if (start.sectionIndex !== end.sectionIndex || !(bodyBlock || cellBlock)) return NEED_BLOCK;
  const first = bodyBlock ? start.paragraphIndex : start.cellParaIndex!;
  const last = bodyBlock ? end.paragraphIndex : end.cellParaIndex!;
  if (last < first) return NEED_BLOCK;
  if (last - first + 1 > CONVERT_MAX_PARAGRAPHS) return `한 번에 ${CONVERT_MAX_PARAGRAPHS}문단까지 바꿀 수 있습니다.`;
  const slices: BlockSlice[] = [];
  for (let paragraph = first; paragraph <= last; paragraph += 1) {
    const length = bodyBlock
      ? wasm.getParagraphLength(start.sectionIndex, paragraph)
      : wasm.getCellParagraphLength(start.sectionIndex, start.parentParaIndex!, start.controlIndex!, start.cellIndex!, paragraph);
    const from = paragraph === first ? start.charOffset : 0;
    const to = paragraph === last ? Math.min(end.charOffset, length) : length;
    if (to <= from) continue;
    const text = bodyBlock
      ? wasm.getTextRange(start.sectionIndex, paragraph, from, to - from)
      : wasm.getTextInCell(start.sectionIndex, start.parentParaIndex!, start.controlIndex!, start.cellIndex!, paragraph, from, to - from);
    slices.push({ paragraph, start: from, text });
  }
  if (slices.length === 0) return NEED_BLOCK;
  return bodyBlock
    ? { kind: 'body', section: start.sectionIndex, slices }
    : { kind: 'cell', section: start.sectionIndex, parentPara: start.parentParaIndex!, control: start.controlIndex!, cell: start.cellIndex!, textbox: start.isTextBox === true, slices };
}

/** One request of the engine's `convertParagraphChars`: the whole new text of one paragraph. */
interface ConvertRequest {
  readonly section: number;
  readonly para: number;
  readonly cell: readonly [number, number, number] | null;
  readonly textbox: boolean;
  readonly text: string;
}

/** The whole text of a paragraph of the block (the slices hold only the selected part of it). */
function paragraphText(wasm: WasmBridge, block: ConvertBlock, paragraph: number): string {
  if (block.kind === 'body') return wasm.getTextRange(block.section, paragraph, 0, wasm.getParagraphLength(block.section, paragraph));
  const length = wasm.getCellParagraphLength(block.section, block.parentPara, block.control, block.cell, paragraph);
  return wasm.getTextInCell(block.section, block.parentPara, block.control, block.cell, paragraph, 0, length);
}

/** The engine request of each changed slice: the paragraph's text with the converted part put back in its place. */
export function buildConvertRequests(wasm: WasmBridge, block: ConvertBlock, changed: readonly { slice: BlockSlice; text: string }[]): ConvertRequest[] {
  return changed.map(({ slice, text }) => {
    const chars = [...paragraphText(wasm, block, slice.paragraph)];
    chars.splice(slice.start, [...slice.text].length, ...text);
    return {
      section: block.section,
      para: block.kind === 'body' ? slice.paragraph : block.parentPara,
      cell: block.kind === 'body' ? null : [block.control, block.cell, slice.paragraph],
      textbox: block.kind === 'cell' && block.textbox,
      text: chars.join(''),
    };
  });
}

/**
 * Writes the converted text over the block, one undo step. Returns how many paragraphs changed; throws when the engine refuses.
 *
 * The engine changes the characters in place (`convertParagraphChars`): a footnote, a picture anchor, a hyperlink or a click-here
 * field, a tab and the character shapes stay at the character numbers they had. Writing the block with `replaceText` instead
 * moves every control and field boundary inside it to the end of the new text. The engine takes all paragraphs in one call, checks
 * them all first and pages the document once, so a refusal changes nothing.
 */
export function applyConversion(services: CommandServices, block: ConvertBlock, convert: (text: string) => string): number {
  const ih = services.getInputHandler();
  if (!ih) return 0;
  const changed = convertSlices(block.slices, convert);
  if (changed.length === 0) return 0;
  const requests = JSON.stringify(buildConvertRequests(services.wasm, block, changed));
  const before = ih.getCursorPosition();
  ih.executeOperation({
    kind: 'snapshot',
    operationType: 'convertChars',
    operation: (wasm) => {
      const result = JSON.parse((wasm as unknown as { doc: ConvertEngine }).doc.convertParagraphChars(requests)) as { ok?: boolean };
      if (result.ok !== true) throw new Error('convertParagraphChars not ok');
      return before;
    },
  });
  ih.focus();
  return changed.length;
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className?: string, text?: string): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

/** What a dialog builds: its body and a reader of the conversion it holds. */
interface DialogParts {
  readonly body: HTMLElement;
  readonly read: () => (text: string) => string;
}

/** The shared shell of the three dialogs: the block, the official button 바꾸기 and the failure rule of `applyThroughRouter`. */
class ConvertDialog extends ModalDialog {
  private read!: () => (text: string) => string;

  constructor(title: string, private readonly services: CommandServices, private readonly block: ConvertBlock, private readonly makeParts: () => DialogParts) {
    super(title, 360);
  }

  protected createBody(): HTMLElement {
    const parts = this.makeParts();
    this.read = parts.read;
    return parts.body;
  }

  override show(): void {
    super.show();
    const confirm = this.dialog.querySelector('.dialog-btn-primary');
    if (confirm) confirm.textContent = '바꾸기';
  }

  protected onConfirm(): boolean {
    try {
      applyConversion(this.services, this.block, this.read());
      return true;
    } catch (err) {
      // A failure keeps the dialog open with the options the person chose.
      console.warn('[글자 바꾸기] 실패:', err);
      showToast({ message: '글자를 바꾸지 못했습니다.' });
      return false;
    }
  }
}

function radioGroup<T extends string>(title: string, name: string, items: readonly (readonly [T, string])[]): { section: HTMLElement; value: () => T } {
  const section = el('div', 'dialog-section');
  section.appendChild(el('div', 'dialog-section-title', title));
  const group = el('div', 'nd-radio-group');
  const radios: HTMLInputElement[] = [];
  items.forEach(([value, label], index) => {
    const wrap = el('label', 'nd-radio-label');
    const radio = el('input');
    radio.type = 'radio';
    radio.name = name;
    radio.value = value;
    radio.checked = index === 0;
    radios.push(radio);
    wrap.append(radio, el('span', undefined, label));
    group.appendChild(wrap);
  });
  section.appendChild(group);
  return { section, value: () => (radios.find((radio) => radio.checked)?.value ?? items[0][0]) as T };
}

const caseParts = (): DialogParts => {
  const modes = radioGroup<CaseMode>('바꿀 방법', 'change-case-mode', CASE_MODES);
  return { body: modes.section, read: () => { const mode = modes.value(); return (text) => convertCase(text, mode); } };
};

const widthParts = (): DialogParts => {
  const body = el('div');
  const direction = radioGroup<WidthDirection>('바꿀 방법', 'change-width-direction', [['half', '모두 반각으로'], ['full', '모두 전각으로']]);
  body.appendChild(direction.section);
  const targets = el('div', 'dialog-section');
  targets.appendChild(el('div', 'dialog-section-title', '바꿀 대상'));
  const checks = new Map<keyof WidthTargets, HTMLInputElement>();
  for (const [key, label] of WIDTH_TARGETS) {
    const row = el('div', 'dialog-row');
    const wrap = el('label', 'dialog-checkbox');
    const check = el('input');
    check.type = 'checkbox';
    check.checked = key === 'digits' || key === 'letters';
    checks.set(key, check);
    wrap.append(check, el('span', undefined, label));
    row.appendChild(wrap);
    targets.appendChild(row);
  }
  body.appendChild(targets);
  return {
    body,
    read: () => {
      const way = direction.value();
      const on = Object.fromEntries([...checks].map(([key, check]) => [key, check.checked])) as unknown as WidthTargets;
      return (text) => convertWidth(text, way, on);
    },
  };
};

const kanaParts = (): DialogParts => {
  const directions = radioGroup<KanaDirection>('바꿀 방법', 'change-kana-direction', KANA_DIRECTIONS);
  return { body: directions.section, read: () => { const way = directions.value(); return (text) => convertKana(text, way); } };
};

/** The command of one dialog: needs a block, says so otherwise. */
function convertCommand(id: string, label: string, parts: () => DialogParts): CommandDef {
  return {
    id,
    label,
    opensDialog: true,
    canExecute: (ctx) => ctx.hasDocument && ctx.isEditable && !ctx.isFormMode && ctx.hasSelection,
    execute(services) {
      const ih = services.getInputHandler();
      if (!ih) return;
      const block = readConvertBlock(ih, services.wasm);
      if (typeof block === 'string') {
        showToast({ message: block });
        return;
      }
      new ConvertDialog(label, services, block, parts).show();
    },
  };
}

export const changeCaseCommand = convertCommand(CHANGE_CASE_COMMAND_ID, '대문자/소문자 바꾸기', caseParts);
export const changeWidthCommand = convertCommand(CHANGE_WIDTH_COMMAND_ID, '전각/반각 바꾸기', widthParts);
export const changeKanaCommand = convertCommand(CHANGE_KANA_COMMAND_ID, '일어 바꾸기', kanaParts);
