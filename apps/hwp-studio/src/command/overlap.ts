// EasyOffice: 입력 > 글자 겹치기 (PD-452). The official dialog (help page 글자 겹치기): 겹쳐 쓸 글자, 겹치기 종류 (글자끼리 겹치기, 모양과 겹치기
// with its shapes), 모양 안에 글자 겹치기, 글자 크기 조절 and 넣기. Built from the editor's own dialog kit (`ModalDialog`,
// `.dialog-section`, `.dialog-row`, `.dialog-radio-group`, `.dialog-select`, `.dialog-input`). The model and the engine call are
// overlap-model.ts. One undo step (a snapshot of the document). Not in a header, footer or footnote (a caret space of its own).
import { ModalDialog } from '@/ui/dialog';
import { applyThroughRouter } from '@/ui/dialog-apply';
import { showToast } from '@/ui/toast';
import type { CommandDef, CommandServices } from '@/command/types';
import type { WasmBridge } from '@/core/wasm-bridge';
import {
  OVERLAP_MAX_CHARS,
  OVERLAP_OTHER_SHAPES,
  OVERLAP_SHAPES,
  OVERLAP_SIZE_PERCENTS,
  cleanOverlapText,
  insertOverlapAtCaret,
  type OverlapChoice,
  type OverlapEngine,
} from './overlap-model.ts';

export const OVERLAP_COMMAND_ID = 'insert:char-overlap';
const OTHER_VALUE = 'other';

const engineOf = (wasm: WasmBridge): OverlapEngine => (wasm as unknown as { doc: OverlapEngine }).doc;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className?: string, text?: string): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

export class OverlapDialog extends ModalDialog {
  private textInput!: HTMLInputElement;
  private lettersRadio!: HTMLInputElement;
  private shapeRadios: HTMLInputElement[] = [];
  private otherSelect!: HTMLSelectElement;
  private insideCheck!: HTMLInputElement;
  private sizeSelect!: HTMLSelectElement;

  constructor(private readonly services: CommandServices) {
    super('글자 겹치기', 380);
  }

  protected createBody(): HTMLElement {
    const body = el('div');

    const textRow = el('div', 'dialog-row');
    textRow.appendChild(el('span', 'dialog-label', '겹쳐 쓸 글자'));
    this.textInput = el('input', 'dialog-input');
    this.textInput.type = 'text';
    this.textInput.maxLength = OVERLAP_MAX_CHARS;
    // The dialog takes no blank (the help page): a blank typed is dropped.
    this.textInput.addEventListener('input', () => {
      const cleaned = cleanOverlapText(this.textInput.value);
      if (cleaned !== this.textInput.value) this.textInput.value = cleaned;
    });
    textRow.appendChild(this.textInput);
    body.appendChild(textRow);

    const kind = el('div', 'dialog-section');
    kind.appendChild(el('div', 'dialog-section-title', '겹치기 종류'));
    const group = el('div', 'nd-radio-group');
    this.lettersRadio = this.radio(group, 'overlap-kind', 'letters', '글자끼리 겹치기', true);
    group.appendChild(el('div', 'dialog-label', '모양과 겹치기'));
    for (const shape of OVERLAP_SHAPES) {
      this.shapeRadios.push(this.radio(group, 'overlap-kind', String(shape.code), shape.label, false));
    }
    const otherRow = el('div', 'dialog-row');
    this.shapeRadios.push(this.radio(otherRow, 'overlap-kind', OTHER_VALUE, '기타 문자', false));
    this.otherSelect = el('select', 'dialog-select');
    this.otherSelect.setAttribute('aria-label', '기타 문자 모양');
    for (const shape of OVERLAP_OTHER_SHAPES) {
      const option = el('option', undefined, shape.label);
      option.value = String(shape.code);
      this.otherSelect.appendChild(option);
    }
    otherRow.appendChild(this.otherSelect);
    group.appendChild(otherRow);
    kind.appendChild(group);
    body.appendChild(kind);

    const options = el('div', 'dialog-section');
    const insideRow = el('div', 'dialog-row');
    const insideLabel = el('label', 'dialog-checkbox');
    this.insideCheck = el('input');
    this.insideCheck.type = 'checkbox';
    insideLabel.append(this.insideCheck, el('span', undefined, '모양 안에 글자 겹치기'));
    insideRow.appendChild(insideLabel);
    options.appendChild(insideRow);
    const sizeRow = el('div', 'dialog-row');
    sizeRow.appendChild(el('span', 'dialog-label', '글자 크기 조절'));
    this.sizeSelect = el('select', 'dialog-select');
    for (const percent of OVERLAP_SIZE_PERCENTS) {
      const option = el('option', undefined, `${percent}%`);
      option.value = String(percent);
      this.sizeSelect.appendChild(option);
    }
    this.sizeSelect.value = '100';
    sizeRow.appendChild(this.sizeSelect);
    options.appendChild(sizeRow);
    body.appendChild(options);

    // The shape options only mean something with 모양과 겹치기.
    const sync = () => {
      const withShape = !this.lettersRadio.checked;
      this.insideCheck.disabled = !withShape;
      this.sizeSelect.disabled = !withShape;
      this.otherSelect.disabled = !this.shapeRadios.at(-1)!.checked;
    };
    for (const radio of [this.lettersRadio, ...this.shapeRadios]) radio.addEventListener('change', sync);
    sync();
    return body;
  }

  override show(): void {
    super.show();
    // The official button of this dialog is 넣기.
    const confirm = this.dialog.querySelector('.dialog-btn-primary');
    if (confirm) confirm.textContent = '넣기';
  }

  private radio(parent: HTMLElement, name: string, value: string, label: string, checked: boolean): HTMLInputElement {
    const wrap = el('label', 'nd-radio-label');
    const input = el('input');
    input.type = 'radio';
    input.name = name;
    input.value = value;
    input.checked = checked;
    wrap.append(input, el('span', undefined, label));
    parent.appendChild(wrap);
    return input;
  }

  /** The choice the dialog holds. */
  readChoice(): OverlapChoice {
    const picked = this.shapeRadios.find((radio) => radio.checked);
    const shape = picked ? (picked.value === OTHER_VALUE ? Number(this.otherSelect.value) : Number(picked.value)) : OVERLAP_SHAPES[0].code;
    return {
      text: this.textInput.value,
      kind: this.lettersRadio.checked ? 'letters' : 'shape',
      shape,
      overlapInside: this.insideCheck.checked,
      sizePercent: Number(this.sizeSelect.value),
    };
  }

  protected onConfirm(): boolean {
    const ih = this.services.getInputHandler();
    if (!ih) return false;
    if (ih.isInSeparateCaretSpace()) {
      showToast({ message: '머리말·꼬리말·각주 안에는 글자 겹치기를 넣을 수 없습니다.' });
      return false;
    }
    const choice = this.readChoice();
    const caret = ih.getCursorPosition();
    const apply = () => insertOverlapAtCaret(engineOf(this.services.wasm), caret, choice);
    const done = applyThroughRouter({
      services: this.services,
      label: 'OverlapDialog',
      operationType: 'insertCharOverlap',
      operation: () => { apply(); return caret; },
      fallback: apply,
    });
    if (!done) showToast({ message: '글자 겹치기를 넣지 못했습니다. 겹쳐 쓸 글자는 공백 없이 한 글자에서 아홉 글자까지입니다.' });
    return done;
  }
}

export const overlapCommand: CommandDef = {
  id: OVERLAP_COMMAND_ID,
  label: '글자 겹치기',
  opensDialog: true,
  canExecute: (ctx) => ctx.hasDocument && ctx.isEditable && !ctx.isFormMode,
  execute(services) {
    new OverlapDialog(services).show();
  },
};
