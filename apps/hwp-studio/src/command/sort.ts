// EasyOffice: 도구 > 정렬 (PD-447). The official 정렬 dialog of a block (help page 도구-정렬): 정렬 기준 (위치, 형식), 필드 구분,
// 정렬 설정 and the 실행 button. The order is computed by sort-model.ts; the engine moves the paragraphs with the local rhwp patch
// calls `permuteParagraphs` (a block of body paragraphs) and `permuteCellParagraphs` (a block of cells of one table column, the
// only table block the official page allows: two or more rows, one column, no 위치). One undo step (a snapshot of the document).
// The dialog is built from the editor's own dialog kit (`ModalDialog`, `.dialog-section`, `.dialog-row`, `.dialog-select`).
import { ModalDialog } from '@/ui/dialog';
import { showToast } from '@/ui/toast';
import type { CommandDef, CommandServices } from '@/command/types';
import type { InputHandler } from '@/engine/input-handler';
import type { WasmBridge } from '@/core/wasm-bridge';
import {
  DEFAULT_SORT_OPTIONS,
  SORT_MAX_FIELDS,
  SORT_MAX_ITEMS,
  SORT_MAX_KEYS,
  SORT_MAX_KEY_CHARS,
  SORT_MAX_SYMBOLS,
  isIdentityOrder,
  sortOrder,
  type SortDelimiter,
  type SortFormat,
  type SortKey,
  type SortOptions,
} from './sort-model.ts';

export const SORT_COMMAND_ID = 'tool:sort';

/** A run of body paragraphs, or the cells of one table column, that the block holds. */
export type SortBlock =
  | { readonly kind: 'body'; readonly section: number; readonly start: number; readonly count: number }
  | { readonly kind: 'cells'; readonly section: number; readonly parentPara: number; readonly control: number; readonly cells: readonly number[] };

interface SortEngine {
  permuteParagraphs(section: number, start: number, order: Uint32Array): string;
  permuteCellParagraphs(section: number, parentPara: number, control: number, cells: Uint32Array, order: Uint32Array): string;
}

const engineOf = (wasm: WasmBridge): SortEngine => (wasm as unknown as { doc: SortEngine }).doc;

const NEED_BLOCK = '정렬할 범위를 블록으로 지정하세요. 문단 두 개 이상이나, 표의 한 열에서 두 줄 이상의 셀입니다.';

/** The block of the caret's selection, or the reason there is none. */
export function readSortBlock(ih: InputHandler, wasm: WasmBridge): SortBlock | string {
  // A header, footer or footnote has a caret space of its own; its selection is not a run of body paragraphs.
  if (ih.isInSeparateCaretSpace()) return NEED_BLOCK;
  if (ih.isInCellSelectionMode()) return readCellBlock(ih, wasm);
  const selection = ih.getSelection();
  if (!selection) return NEED_BLOCK;
  const { start, end } = selection;
  if (start.parentParaIndex !== undefined || end.parentParaIndex !== undefined || start.sectionIndex !== end.sectionIndex) {
    return NEED_BLOCK;
  }
  // A block that ends at the start of a paragraph does not hold that paragraph.
  const last = end.charOffset === 0 && end.paragraphIndex > start.paragraphIndex ? end.paragraphIndex - 1 : end.paragraphIndex;
  const count = last - start.paragraphIndex + 1;
  if (count < 2) return NEED_BLOCK;
  if (count > SORT_MAX_ITEMS) return `정렬은 한 번에 ${SORT_MAX_ITEMS}개까지입니다.`;
  return { kind: 'body', section: start.sectionIndex, start: start.paragraphIndex, count };
}

function readCellBlock(ih: InputHandler, wasm: WasmBridge): SortBlock | string {
  const range = ih.getSelectedCellRange();
  const context = ih.getCellTableContext();
  if (!range || !context) return NEED_BLOCK;
  if ((context.cellPath?.length ?? 0) > 1) return '표 안의 표는 정렬할 수 없습니다.';
  if (range.startCol !== range.endCol) return '가로로 두 칸 이상을 셀 블록으로 잡아 정렬할 수는 없습니다.';
  if (range.endRow <= range.startRow) return NEED_BLOCK;
  if (ih.hasExcludedCellSelection()) return NEED_BLOCK;
  const rows = range.endRow - range.startRow + 1;
  if (rows > SORT_MAX_ITEMS) return `정렬은 한 번에 ${SORT_MAX_ITEMS}개까지입니다.`;
  const found: { cell: number; row: number }[] = [];
  const { cellCount } = wasm.getTableDimensions(context.sec, context.ppi, context.ci);
  for (let cell = 0; cell < cellCount; cell++) {
    const info = wasm.getCellInfo(context.sec, context.ppi, context.ci, cell);
    if (info.col === range.startCol && info.row >= range.startRow && info.row <= range.endRow) {
      if (info.rowSpan !== 1 || info.colSpan !== 1) return '합쳐진 셀이 있는 블록은 정렬할 수 없습니다.';
      found.push({ cell, row: info.row });
    }
  }
  if (found.length !== rows) return '합쳐진 셀이 있는 블록은 정렬할 수 없습니다.';
  found.sort((a, b) => a.row - b.row);
  return { kind: 'cells', section: context.sec, parentPara: context.ppi, control: context.ci, cells: found.map((item) => item.cell) };
}

/** The text each item of the block holds (the first part of it), in the block's order. */
export function readBlockTexts(wasm: WasmBridge, block: SortBlock): string[] {
  if (block.kind === 'body') {
    return Array.from({ length: block.count }, (_, index) => {
      const para = block.start + index;
      return wasm.getTextRange(block.section, para, 0, Math.min(wasm.getParagraphLength(block.section, para), SORT_MAX_KEY_CHARS));
    });
  }
  return block.cells.map((cell) => {
    const count = Math.min(wasm.getCellParagraphCount(block.section, block.parentPara, block.control, cell), 8);
    const parts: string[] = [];
    for (let para = 0; para < count; para++) {
      const length = wasm.getCellParagraphLength(block.section, block.parentPara, block.control, cell, para);
      parts.push(wasm.getTextInCell(block.section, block.parentPara, block.control, cell, para, 0, Math.min(length, SORT_MAX_KEY_CHARS)));
    }
    return parts.join('\n');
  });
}

/** Sorts the block with `options`; returns false when nothing had to move. Throws when the engine refuses. */
export function sortBlock(services: CommandServices, block: SortBlock, options: SortOptions): boolean {
  const ih = services.getInputHandler();
  if (!ih) return false;
  const order = sortOrder(readBlockTexts(services.wasm, block), options);
  if (isIdentityOrder(order)) return false;
  const before = ih.getCursorPosition();
  const indices = Uint32Array.from(order);
  ih.executeOperation({
    kind: 'snapshot',
    operationType: 'sortBlock',
    operation: (wasm) => {
      const engine = engineOf(wasm);
      const raw = block.kind === 'body'
        ? engine.permuteParagraphs(block.section, block.start, indices)
        : engine.permuteCellParagraphs(block.section, block.parentPara, block.control, Uint32Array.from(block.cells), indices);
      if ((JSON.parse(raw) as { ok?: boolean }).ok !== true) throw new Error('sortBlock not ok');
      return block.kind === 'body' ? { sectionIndex: block.section, paragraphIndex: block.start, charOffset: 0 } : before;
    },
  });
  return true;
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className?: string, text?: string): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

const KEY_LABELS = ['첫 번째', '두 번째', '세 번째'] as const;
const FORMAT_LABELS: readonly (readonly [SortFormat, string])[] = [['hangul', '글자(가나다)'], ['code', '코드']];
const DELIMITER_LABELS: readonly (readonly [SortDelimiter, string])[] = [['space', '빈칸'], ['tab', '탭'], ['comma', '쉼표'], ['symbol', '기호']];
const NO_KEY = -1;

export class SortDialog extends ModalDialog {
  private readonly positions: HTMLSelectElement[] = [];
  private readonly formats: HTMLSelectElement[] = [];
  private readonly delimiters = new Map<SortDelimiter, HTMLInputElement>();
  private symbolsInput!: HTMLInputElement;
  private backToFront!: HTMLInputElement;
  private finalFirst!: HTMLInputElement;

  constructor(private readonly services: CommandServices, private readonly block: SortBlock) {
    super('정렬', 400);
  }

  protected createBody(): HTMLElement {
    const inCells = this.block.kind === 'cells';
    const body = el('div');

    const keys = el('div', 'dialog-section');
    keys.appendChild(el('div', 'dialog-section-title', '정렬 기준'));
    for (let index = 0; index < SORT_MAX_KEYS; index++) {
      const row = el('div', 'dialog-row');
      row.appendChild(el('span', 'dialog-label', KEY_LABELS[index]));
      const position = el('select', 'dialog-select');
      position.setAttribute('aria-label', `${KEY_LABELS[index]} 위치`);
      if (index > 0) position.appendChild(this.option(String(NO_KEY), '사용 안 함'));
      position.appendChild(this.option('0', '문단'));
      for (let field = 1; field <= SORT_MAX_FIELDS; field++) position.appendChild(this.option(String(field), `필드 ${field}`));
      position.value = index === 0 ? '0' : String(NO_KEY);
      const format = el('select', 'dialog-select');
      format.setAttribute('aria-label', `${KEY_LABELS[index]} 형식`);
      for (const [value, label] of FORMAT_LABELS) format.appendChild(this.option(value, label));
      // The official page: in a table the 위치 cannot be set, so only the first 정렬 기준 is open and its 위치 is 문단.
      if (inCells) {
        position.disabled = true;
        format.disabled = index > 0;
      }
      this.positions.push(position);
      this.formats.push(format);
      row.append(position, format);
      keys.appendChild(row);
    }
    body.appendChild(keys);

    const delimiter = el('div', 'dialog-section');
    delimiter.appendChild(el('div', 'dialog-section-title', '필드 구분'));
    const group = el('div', 'dialog-radio-group');
    for (const [value, label] of DELIMITER_LABELS) {
      const item = el('label');
      const radio = el('input');
      radio.type = 'radio';
      radio.name = 'sort-delimiter';
      radio.value = value;
      radio.checked = value === DEFAULT_SORT_OPTIONS.delimiter;
      radio.disabled = inCells;
      radio.addEventListener('change', () => { this.symbolsInput.disabled = inCells || value !== 'symbol'; });
      this.delimiters.set(value, radio);
      item.append(radio, el('span', undefined, label));
      group.appendChild(item);
    }
    this.symbolsInput = el('input', 'dialog-input');
    this.symbolsInput.type = 'text';
    this.symbolsInput.maxLength = SORT_MAX_SYMBOLS;
    this.symbolsInput.disabled = true;
    this.symbolsInput.setAttribute('aria-label', '필드 구분 기호');
    group.appendChild(this.symbolsInput);
    delimiter.appendChild(group);
    body.appendChild(delimiter);

    const settings = el('div', 'dialog-section');
    settings.appendChild(el('div', 'dialog-section-title', '정렬 설정'));
    this.backToFront = this.checkbox(settings, '뒤에서 앞으로 비교');
    this.finalFirst = this.checkbox(settings, '종성/중성/초성 순으로 비교');
    body.appendChild(settings);
    return body;
  }

  override show(): void {
    super.show();
    // The official button of this dialog is 실행.
    const confirm = this.dialog.querySelector('.dialog-btn-primary');
    if (confirm) confirm.textContent = '실행';
  }

  private option(value: string, label: string): HTMLOptionElement {
    const option = el('option', undefined, label);
    option.value = value;
    return option;
  }

  private checkbox(parent: HTMLElement, label: string): HTMLInputElement {
    const row = el('div', 'dialog-row');
    const wrap = el('label', 'dialog-checkbox');
    const input = el('input');
    input.type = 'checkbox';
    wrap.append(input, el('span', undefined, label));
    row.appendChild(wrap);
    parent.appendChild(row);
    return input;
  }

  /** The options the dialog holds. */
  readOptions(): SortOptions {
    const keys: SortKey[] = [];
    this.positions.forEach((select, index) => {
      const position = Number(select.value);
      if (position !== NO_KEY) keys.push({ position, format: this.formats[index].value as SortFormat });
    });
    const delimiter = [...this.delimiters].find(([, radio]) => radio.checked)?.[0] ?? 'space';
    return {
      keys,
      delimiter,
      symbols: this.symbolsInput.value,
      backToFront: this.backToFront.checked,
      finalFirst: this.finalFirst.checked,
    };
  }

  protected onConfirm(): boolean {
    // A failure keeps the dialog open with the values the person typed (the rule of `applyThroughRouter`).
    try {
      sortBlock(this.services, this.block, this.readOptions());
      this.services.getInputHandler()?.focus();
      return true;
    } catch (err) {
      console.warn('[SortDialog] 정렬 실패:', err);
      showToast({ message: '정렬하지 못했습니다.' });
      return false;
    }
  }
}

export const sortCommand: CommandDef = {
  id: SORT_COMMAND_ID,
  label: '정렬',
  opensDialog: true,
  canExecute: (ctx) => ctx.hasDocument && ctx.isEditable && !ctx.isFormMode && (ctx.hasSelection || ctx.hasMultiCellSelection),
  execute(services) {
    const ih = services.getInputHandler();
    if (!ih) return;
    const block = readSortBlock(ih, services.wasm);
    if (typeof block === 'string') {
      showToast({ message: block });
      return;
    }
    new SortDialog(services, block).show();
  },
};
