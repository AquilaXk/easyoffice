// EasyOffice: 서식 > 개요 번호 모양 (PD-447), Ctrl+K,O. The dialog follows the official help page: 시작 번호 방식 (앞 구역의 개요 번호에
// 이어, 새 번호로 시작 and the 1수준 시작 번호), 적용 범위 (새 구역으로, 문서 전체, 현재 구역), the list of shapes and 설정. It is built from the
// editor's own dialog kit (`ModalDialog`, `.dialog-section`, `.dialog-row`, the radio list `.nd-radio-group` of the 문단 번호 모양 dialog).
// The model and the engine calls are outline-model.ts.
import { ModalDialog } from '@/ui/dialog';
import { applyThroughRouter } from '@/ui/dialog-apply';
import { showToast } from '@/ui/toast';
import type { CommandDef, CommandServices } from '@/command/types';
import type { WasmBridge } from '@/core/wasm-bridge';
import {
  OUTLINE_SHAPES,
  OUTLINE_START_MAX,
  applyOutlineShape,
  type OutlineChoice,
  type OutlineEngine,
  type OutlineScope,
} from './outline-model.ts';

export const OUTLINE_SHAPE_COMMAND_ID = 'format:outline-shape';

const engineOf = (wasm: WasmBridge): OutlineEngine => (wasm as unknown as { doc: OutlineEngine }).doc;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className?: string, text?: string): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

const SCOPES: readonly (readonly [OutlineScope, string])[] = [
  ['new-section', '새 구역으로'],
  ['whole-document', '문서 전체'],
  ['current-section', '현재 구역'],
];

export class OutlineShapeDialog extends ModalDialog {
  private readonly shapes: HTMLInputElement[] = [];
  private readonly scopes = new Map<OutlineScope, HTMLInputElement>();
  private continueRadio!: HTMLInputElement;
  private restartRadio!: HTMLInputElement;
  private startInput!: HTMLInputElement;

  constructor(private readonly services: CommandServices) {
    super('개요 번호 모양', 420);
  }

  protected createBody(): HTMLElement {
    const body = el('div');

    const start = el('div', 'dialog-section');
    start.appendChild(el('div', 'dialog-section-title', '시작 번호 방식'));
    this.continueRadio = this.radio(start, 'outline-start', '앞 구역의 개요 번호에 이어', true);
    const restartRow = el('div', 'dialog-row');
    this.restartRadio = this.radio(restartRow, 'outline-start', '새 번호로 시작', false);
    restartRow.appendChild(el('span', 'dialog-label', '1수준 시작 번호'));
    this.startInput = el('input', 'dialog-input');
    this.startInput.type = 'number';
    this.startInput.min = '1';
    this.startInput.max = String(OUTLINE_START_MAX);
    this.startInput.step = '1';
    this.startInput.value = '1';
    this.startInput.disabled = true;
    restartRow.appendChild(this.startInput);
    start.appendChild(restartRow);
    for (const radio of [this.continueRadio, this.restartRadio]) {
      radio.addEventListener('change', () => { this.startInput.disabled = !this.restartRadio.checked; });
    }
    body.appendChild(start);

    const scope = el('div', 'dialog-section');
    scope.appendChild(el('div', 'dialog-section-title', '적용 범위'));
    const scopeGroup = el('div', 'dialog-radio-group');
    for (const [value, label] of SCOPES) {
      const wrap = el('label');
      const radio = el('input');
      radio.type = 'radio';
      radio.name = 'outline-scope';
      radio.value = value;
      radio.checked = value === 'current-section';
      this.scopes.set(value, radio);
      wrap.append(radio, el('span', undefined, label));
      scopeGroup.appendChild(wrap);
    }
    scope.appendChild(scopeGroup);
    body.appendChild(scope);

    const shapes = el('div', 'dialog-section');
    shapes.appendChild(el('div', 'dialog-section-title', '개요 번호 모양'));
    const list = el('div', 'nd-radio-group');
    OUTLINE_SHAPES.forEach((shape, index) => {
      const label = el('label', 'nd-radio-label');
      const radio = el('input');
      radio.type = 'radio';
      radio.name = 'outline-shape';
      radio.value = shape.id;
      radio.checked = index === 0;
      this.shapes.push(radio);
      label.append(radio, el('span', undefined, shape.label));
      list.appendChild(label);
    });
    shapes.appendChild(list);
    body.appendChild(shapes);
    return body;
  }

  override show(): void {
    super.show();
    // The official button of this dialog is 설정.
    const confirm = this.dialog.querySelector('.dialog-btn-primary');
    if (confirm) confirm.textContent = '설정';
  }

  private radio(parent: HTMLElement, name: string, label: string, checked: boolean): HTMLInputElement {
    const wrap = el('label', 'dialog-checkbox');
    const input = el('input');
    input.type = 'radio';
    input.name = name;
    input.checked = checked;
    wrap.append(input, el('span', undefined, label));
    parent.appendChild(wrap);
    return input;
  }

  /** The choice the dialog holds. */
  readChoice(): OutlineChoice {
    return {
      shape: this.shapes.find((radio) => radio.checked)?.value ?? OUTLINE_SHAPES[0].id,
      scope: [...this.scopes].find(([, radio]) => radio.checked)?.[0] ?? 'current-section',
      restart: this.restartRadio.checked,
      startNumber: Math.trunc(Number(this.startInput.value)),
    };
  }

  protected onConfirm(): boolean {
    const choice = this.readChoice();
    const ih = this.services.getInputHandler();
    // The caret of a header, footer or footnote is not a place of the body: the section it names could be another one.
    if (!ih) return false;
    if (ih.isInSeparateCaretSpace()) {
      showToast({ message: '머리말·꼬리말·각주 안에서는 개요 번호 모양을 바꿀 수 없습니다. 본문으로 나온 뒤 고르세요.' });
      return false;
    }
    const caret = ih.getCursorPosition();
    const apply = () => { applyOutlineShape(engineOf(this.services.wasm), caret, choice); };
    return applyThroughRouter({
      services: this.services,
      label: 'OutlineShapeDialog',
      operationType: 'setOutlineShape',
      operation: (handler) => { apply(); return choice.scope === 'new-section' ? handler.getCursorPosition() : caret; },
      fallback: apply,
    });
  }
}

export const outlineShapeCommand: CommandDef = {
  id: OUTLINE_SHAPE_COMMAND_ID,
  label: '개요 번호 모양',
  shortcutLabel: 'Ctrl+K,O',
  opensDialog: true,
  canExecute: (ctx) => ctx.hasDocument && ctx.isEditable && !ctx.isFormMode,
  execute(services) {
    new OutlineShapeDialog(services).show();
  },
};
