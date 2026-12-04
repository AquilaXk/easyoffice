// EasyOffice: 입력 > 날짜/시간/파일 이름 (PD-447). Three official commands (the help pages of the 입력 menu):
//  - 날짜/시간 문자열 (Ctrl+K,D) writes today as ordinary text at the caret (`insertText`, nothing new in the engine),
//  - 날짜/시간 코드 (Ctrl+K,C) puts a `%dte` field that the program writes again whenever the document is opened,
//    through the local rhwp patch `insertDateField` / `insertDateFieldInCell` (PD-447; the engine had no call for it),
//  - 날짜/시간 형식 (Ctrl+K,F) is the dialog with 국가 선택, 기본 형식 and the two buttons 날짜/시간 코드 and 날짜/시간 문자열.
// The dialog is built from the editor's own dialog kit (`ModalDialog`, `.dialog-section`, `.dialog-row`, `.dialog-select`,
// the radio list of `.nd-radio-group`). The model (formats, writer, refresh at open) is date-time-model.ts.
import { ModalDialog } from '@/ui/dialog';
import { showToast } from '@/ui/toast';
import { insertTextWithMutationEffects } from '@/engine/command';
import type { CommandDef, CommandServices } from '@/command/types';
import type { DocumentPosition } from '@/core/types';
import {
  DATE_COUNTRIES,
  formatDateTime,
  findCountry,
  readDateChoice,
  writeDateChoice,
  type DateFormatChoice,
} from './date-time-model.ts';

export const DATE_STRING_COMMAND_ID = 'insert:date-string';
export const DATE_CODE_COMMAND_ID = 'insert:date-code';
export const DATE_FORMAT_COMMAND_ID = 'insert:date-format';

interface DateFieldEngine {
  insertDateField(section: number, paragraph: number, charOffset: number, command: string, text: string): string;
  insertDateFieldInCell(
    section: number, parentParagraph: number, control: number, cell: number, cellParagraph: number,
    charOffset: number, isTextbox: boolean, command: string, text: string,
  ): string;
}

const engineOf = (services: CommandServices): DateFieldEngine =>
  (services.wasm as unknown as { doc: DateFieldEngine }).doc;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className?: string, text?: string): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

/** The caret of a table cell or text box of the first level, or of the body. Deeper nested tables are not handled. */
const isFirstLevelCell = (pos: DocumentPosition): boolean =>
  pos.parentParaIndex !== undefined && pos.controlIndex !== undefined && pos.cellIndex !== undefined
  && pos.cellParaIndex !== undefined && (pos.cellPath?.length ?? 1) <= 1;

const isNestedCell = (pos: DocumentPosition): boolean => (pos.cellPath?.length ?? 0) > 1;

const SEPARATE_SPACE_MESSAGE = '머리말·꼬리말·각주 안에는 날짜/시간을 넣을 수 없습니다.';

/** Writes today as plain text at the caret, one undo step. */
export function insertDateString(services: CommandServices, choice: DateFormatChoice = readDateChoice(), now: Date = new Date()): boolean {
  const ih = services.getInputHandler();
  if (!ih) return false;
  // In a header, footer or footnote the caret is in a space of its own: the position below would be a stale place of the body.
  if (ih.isInSeparateCaretSpace()) {
    showToast({ message: SEPARATE_SPACE_MESSAGE });
    return false;
  }
  const text = formatDateTime(choice.format, now, findCountry(choice.country));
  const pos = ih.getCursorPosition();
  ih.executeOperation({
    kind: 'snapshot',
    operationType: 'insertDateString',
    operation: (wasm) => {
      insertTextWithMutationEffects(wasm, pos, text);
      return { ...pos, charOffset: pos.charOffset + text.length };
    },
  });
  ih.focus();
  return true;
}

/** Puts a date code (a `%dte` field with today's text) at the caret, one undo step. */
export function insertDateCode(services: CommandServices, choice: DateFormatChoice = readDateChoice(), now: Date = new Date()): boolean {
  const ih = services.getInputHandler();
  if (!ih) return false;
  if (ih.isInSeparateCaretSpace()) {
    showToast({ message: SEPARATE_SPACE_MESSAGE });
    return false;
  }
  const pos = ih.getCursorPosition();
  if (isNestedCell(pos)) {
    showToast({ message: '표 안의 표에는 날짜/시간 코드를 넣을 수 없습니다.' });
    return false;
  }
  // A text box caret without the cell fields has no place the engine can name: refuse it rather than write into the body.
  if (pos.isTextBox === true && !isFirstLevelCell(pos)) {
    showToast({ message: '이 글상자에는 날짜/시간 코드를 넣을 수 없습니다.' });
    return false;
  }
  const text = formatDateTime(choice.format, now, findCountry(choice.country));
  const engine = engineOf(services);
  try {
    ih.executeOperation({
      kind: 'snapshot',
      operationType: 'insertDateCode',
      operation: () => {
        const raw = isFirstLevelCell(pos)
          ? engine.insertDateFieldInCell(pos.sectionIndex, pos.parentParaIndex!, pos.controlIndex!, pos.cellIndex!, pos.cellParaIndex!, pos.charOffset, pos.isTextBox === true, choice.format, text)
          : engine.insertDateField(pos.sectionIndex, pos.paragraphIndex, pos.charOffset, choice.format, text);
        const result = JSON.parse(raw) as { ok?: boolean; charOffset?: number };
        if (result.ok !== true) throw new Error('insertDateField not ok');
        return { ...pos, charOffset: result.charOffset ?? pos.charOffset };
      },
    });
  } catch (err) {
    // The engine refuses a place inside another field or where one starts; the failed step leaves no undo entry and no change.
    console.warn('[insert:date-code] 날짜/시간 코드를 넣지 못했습니다:', err);
    showToast({ message: '이 자리에는 날짜/시간 코드를 넣을 수 없습니다.' });
    return false;
  }
  ih.focus();
  return true;
}

/** The 날짜/시간 형식 dialog (국가 선택, 기본 형식, 날짜/시간 코드, 날짜/시간 문자열). 확인 keeps the choice, the two buttons also insert. */
export class DateFormatDialog extends ModalDialog {
  private countrySelect!: HTMLSelectElement;
  private list!: HTMLElement;
  private readonly radios: HTMLInputElement[] = [];
  private readonly now = new Date();

  constructor(private readonly services: CommandServices, private choice: DateFormatChoice = readDateChoice()) {
    super('날짜/시간 형식', 380);
  }

  protected createBody(): HTMLElement {
    const body = el('div');
    const countryRow = el('div', 'dialog-row');
    countryRow.appendChild(el('span', 'dialog-label', '국가 선택'));
    this.countrySelect = el('select', 'dialog-select');
    for (const country of DATE_COUNTRIES) {
      const option = el('option', undefined, country.label);
      option.value = country.id;
      this.countrySelect.appendChild(option);
    }
    this.countrySelect.value = this.choice.country;
    this.countrySelect.addEventListener('change', () => {
      this.choice = { country: this.countrySelect.value, format: findCountry(this.countrySelect.value).formats[0] };
      this.fillFormats();
    });
    countryRow.appendChild(this.countrySelect);
    body.appendChild(countryRow);

    const section = el('div', 'dialog-section');
    section.appendChild(el('div', 'dialog-section-title', '기본 형식'));
    this.list = el('div', 'nd-radio-group');
    section.appendChild(this.list);
    body.appendChild(section);
    this.fillFormats();

    const actions = el('div', 'dialog-row');
    actions.append(this.actionButton('날짜/시간 코드', () => insertDateCode(this.services, this.chosen(), this.now)));
    actions.append(this.actionButton('날짜/시간 문자열', () => insertDateString(this.services, this.chosen(), this.now)));
    body.appendChild(actions);
    return body;
  }

  private actionButton(label: string, run: () => boolean): HTMLButtonElement {
    const button = el('button', 'dialog-btn', label);
    button.type = 'button';
    button.addEventListener('click', () => {
      writeDateChoice(this.chosen());
      this.hide();
      run();
    });
    return button;
  }

  private fillFormats(): void {
    const country = findCountry(this.choice.country);
    this.list.replaceChildren();
    this.radios.length = 0;
    for (const format of country.formats) {
      const label = el('label', 'nd-radio-label');
      const radio = el('input');
      radio.type = 'radio';
      radio.name = 'date-time-format';
      radio.value = format;
      radio.checked = format === this.choice.format;
      radio.addEventListener('change', () => { this.choice = { country: country.id, format }; });
      this.radios.push(radio);
      label.append(radio, el('span', undefined, formatDateTime(format, this.now, country)));
      this.list.appendChild(label);
    }
    if (!this.radios.some((radio) => radio.checked)) {
      this.radios[0].checked = true;
      this.choice = { country: country.id, format: country.formats[0] };
    }
  }

  private chosen(): DateFormatChoice {
    const radio = this.radios.find((candidate) => candidate.checked);
    return { country: this.countrySelect.value, format: radio?.value ?? findCountry(this.countrySelect.value).formats[0] };
  }

  protected onConfirm(): boolean {
    writeDateChoice(this.chosen());
    return true;
  }
}

const editableDocument = (ctx: { hasDocument: boolean; isEditable: boolean; isFormMode: boolean }): boolean =>
  ctx.hasDocument && ctx.isEditable && !ctx.isFormMode;

export const dateStringCommand: CommandDef = {
  id: DATE_STRING_COMMAND_ID,
  label: '날짜/시간 문자열',
  shortcutLabel: 'Ctrl+K,D',
  canExecute: editableDocument,
  execute(services) {
    insertDateString(services);
  },
};

export const dateCodeCommand: CommandDef = {
  id: DATE_CODE_COMMAND_ID,
  label: '날짜/시간 코드',
  shortcutLabel: 'Ctrl+K,C',
  canExecute: editableDocument,
  execute(services) {
    insertDateCode(services);
  },
};

export const dateFormatCommand: CommandDef = {
  id: DATE_FORMAT_COMMAND_ID,
  label: '날짜/시간 형식',
  shortcutLabel: 'Ctrl+K,F',
  opensDialog: true,
  canExecute: editableDocument,
  execute(services) {
    new DateFormatDialog(services).show();
  },
};
