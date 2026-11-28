// EasyOffice: 쪽 > 쪽 번호 매기기 (PD-403). The engine call is the reference editor's WASM `setPageNumberPosition`
// (rhwp 0.9, MIT; `getPageNumberPosition` reads it back, see page-number-model.ts); the editor itself has no dialog for it.
// The dialog follows the official 한글 help page (번호 위치 with the ten positions, 번호 모양, 줄표 넣기, 시작 번호) and is built
// from the editor's own dialog kit (`ModalDialog`, `.dialog-section`, `.dialog-row`, `.dialog-radio-group`,
// `.dialog-select`, `.dialog-checkbox`). 시작 번호 is the section's first page number (`SectionDef.pageNum`, the field of the
// editor's 구역 설정); it is written only when the typed number differs from the one the section has.
import { ModalDialog } from '@/ui/dialog';
import { applyThroughRouter } from '@/ui/dialog-apply';
import type { CommandDef, CommandServices } from '@/command/types';
import type { WasmBridge } from '@/core/wasm-bridge';
import {
  EVERY_PAGE_POSITIONS,
  NUMBER_FORMATS,
  ODD_EVEN_POSITIONS,
  START_NUMBER_MAX,
  readPageNumber,
  writePageNumber,
  type PageNumberPosition,
  type PageNumberSetting,
} from './page-number-model.ts';

export const PAGE_NUMBER_COMMAND_ID = 'page:page-number';

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className?: string, text?: string): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

export class PageNumberDialog extends ModalDialog {
  private readonly radios = new Map<PageNumberPosition, HTMLInputElement>();
  private formatSelect!: HTMLSelectElement;
  private dashCheck!: HTMLInputElement;
  private startInput!: HTMLInputElement;
  private startBefore = 1;

  constructor(private readonly wasm: WasmBridge, private readonly section: number, private readonly services?: CommandServices) {
    super('쪽 번호 매기기', 360);
  }

  protected createBody(): HTMLElement {
    const body = el('div');
    const current = readPageNumber(this.wasm, this.section);
    const def = this.wasm.getSectionDef(this.section);
    this.startBefore = def.pageNum > 0 ? def.pageNum : 1;

    const position = el('div', 'dialog-section');
    position.appendChild(el('div', 'dialog-section-title', '번호 위치'));
    position.appendChild(this.group('각 쪽', EVERY_PAGE_POSITIONS, '각 쪽의', current.position));
    position.appendChild(this.group('홀짝수 쪽', ODD_EVEN_POSITIONS, '홀짝수 쪽의', current.position));
    body.appendChild(position);

    const options = el('div', 'dialog-section');
    const formatRow = el('div', 'dialog-row');
    formatRow.appendChild(el('span', 'dialog-label', '번호 모양'));
    this.formatSelect = el('select', 'dialog-select');
    for (const [code, sample] of NUMBER_FORMATS) {
      const option = el('option', undefined, sample);
      option.value = String(code);
      this.formatSelect.appendChild(option);
    }
    this.formatSelect.value = String(current.format);
    formatRow.appendChild(this.formatSelect);
    options.appendChild(formatRow);

    const dashRow = el('div', 'dialog-row');
    const dashLabel = el('label', 'dialog-checkbox');
    this.dashCheck = el('input');
    this.dashCheck.type = 'checkbox';
    this.dashCheck.checked = current.dash;
    dashLabel.append(this.dashCheck, el('span', undefined, '줄표 넣기'));
    dashRow.appendChild(dashLabel);
    options.appendChild(dashRow);

    const startRow = el('div', 'dialog-row');
    startRow.appendChild(el('span', 'dialog-label', '시작 번호'));
    this.startInput = el('input', 'dialog-input');
    this.startInput.type = 'number';
    this.startInput.min = '1';
    this.startInput.max = String(START_NUMBER_MAX);
    this.startInput.step = '1';
    this.startInput.value = String(this.startBefore);
    startRow.appendChild(this.startInput);
    options.appendChild(startRow);
    body.appendChild(options);
    return body;
  }

  private group(title: string, positions: ReadonlyArray<readonly [PageNumberPosition, string]>, prefix: string, selected: PageNumberPosition): HTMLElement {
    const wrap = el('div', 'pn-group');
    wrap.appendChild(el('div', 'dialog-label pn-group-title', title));
    // Three positions in a row (왼쪽·가운데·오른쪽); the four odd/even ones are two by two (바깥쪽 · 안쪽, 위 · 아래).
    const grid = el('div', positions.length === 6 ? 'dialog-radio-group pn-grid' : 'dialog-radio-group pn-grid pn-grid-pairs');
    for (const [code, name] of positions) {
      const label = el('label');
      const radio = el('input');
      radio.type = 'radio';
      radio.name = 'page-number-position';
      radio.value = String(code);
      radio.checked = code === selected;
      radio.setAttribute('aria-label', `${prefix} ${name}`);
      this.radios.set(code, radio);
      label.append(radio, el('span', undefined, name));
      grid.appendChild(label);
    }
    wrap.appendChild(grid);
    return wrap;
  }

  protected onConfirm(): boolean {
    const chosen = [...this.radios].find(([, radio]) => radio.checked)?.[0];
    const start = Math.trunc(Number(this.startInput.value));
    if (chosen === undefined || !Number.isFinite(start) || start < 1 || start > START_NUMBER_MAX) return false;
    const setting: PageNumberSetting = { position: chosen, format: Number(this.formatSelect.value), dash: this.dashCheck.checked };
    const apply = () => {
      writePageNumber(this.wasm, this.section, setting);
      if (start !== this.startBefore) {
        const def = this.wasm.getSectionDef(this.section);
        this.wasm.setSectionDef(this.section, { ...def, pageNum: start });
      }
    };
    return applyThroughRouter({
      services: this.services,
      label: 'PageNumberDialog',
      operationType: 'setPageNumberPosition',
      operation: (ih) => { apply(); return ih.getCursorPosition(); },
      fallback: apply,
    });
  }
}

export const pageNumberCommand: CommandDef = {
  id: PAGE_NUMBER_COMMAND_ID,
  label: '쪽 번호 매기기',
  opensDialog: true,
  canExecute: (ctx) => ctx.hasDocument && ctx.isEditable,
  execute(services) {
    const ih = services.getInputHandler();
    if (!ih || !services.wasm) return;
    new PageNumberDialog(services.wasm, ih.getPosition().sectionIndex, services).show();
  },
};
