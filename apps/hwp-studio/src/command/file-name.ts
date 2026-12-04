// EasyOffice: 입력 > 날짜/시간/파일 이름 > 파일 이름 넣기 (PD-452). The official dialog (help page 파일 이름 넣기) has 형식 (파일 이름만,
// 경로 포함), the check item 양식 모드에서 편집 가능 and 넣기; the result is a code (`%pat` field, command `$F`) whose text follows the
// file name when the document is opened. The engine call is the local rhwp patch `insertFileNameField` / `insertFileNameFieldInCell`
// (the engine only knew the code from header and footer markers). This editor does not know the folder of the file (the shell owns
// the file), so 경로 포함 is shown but cannot be chosen. The help page does not say what a document that was never saved shows;
// here the code shows the name the window shows for it.
import { ModalDialog } from '@/ui/dialog';
import { showToast } from '@/ui/toast';
import type { CommandDef, CommandServices } from '@/command/types';
import type { DocumentPosition } from '@/core/types';
import { FILE_NAME_TEXT_MAX_CHARS } from './date-time-model.ts';

export const FILE_NAME_COMMAND_ID = 'insert:file-name';

interface FileNameEngine {
  insertFileNameField(section: number, paragraph: number, charOffset: number, editable: boolean, text: string): string;
  insertFileNameFieldInCell(
    section: number, parentParagraph: number, control: number, cell: number, cellParagraph: number,
    charOffset: number, isTextbox: boolean, editable: boolean, text: string,
  ): string;
}

const engineOf = (services: CommandServices): FileNameEngine =>
  (services.wasm as unknown as { doc: FileNameEngine }).doc;

const SEPARATE_SPACE_MESSAGE = '머리말·꼬리말·각주 안에는 파일 이름을 넣을 수 없습니다.';

/** The caret of a table cell or text box of the first level (deeper nested tables are not handled). */
const isFirstLevelCell = (pos: DocumentPosition): boolean =>
  pos.parentParaIndex !== undefined && pos.controlIndex !== undefined && pos.cellIndex !== undefined
  && pos.cellParaIndex !== undefined && (pos.cellPath?.length ?? 1) <= 1;

/** Puts a file name code (the name of the open file) at the caret, one undo step. Returns false when nothing was put. */
export function insertFileName(services: CommandServices, editableInFormMode: boolean): boolean {
  const ih = services.getInputHandler();
  if (!ih) return false;
  if (ih.isInSeparateCaretSpace()) {
    showToast({ message: SEPARATE_SPACE_MESSAGE });
    return false;
  }
  const pos = ih.getCursorPosition();
  if ((pos.cellPath?.length ?? 0) > 1 || (pos.isTextBox === true && !isFirstLevelCell(pos))) {
    showToast({ message: '이 자리에는 파일 이름을 넣을 수 없습니다.' });
    return false;
  }
  const text = services.wasm.fileName;
  if (text === '' || [...text].length > FILE_NAME_TEXT_MAX_CHARS || /\p{Cc}/u.test(text)) {
    showToast({ message: '파일 이름이 너무 길거나 올바르지 않아 넣을 수 없습니다.' });
    return false;
  }
  const engine = engineOf(services);
  try {
    ih.executeOperation({
      kind: 'snapshot',
      operationType: 'insertFileName',
      operation: () => {
        const raw = isFirstLevelCell(pos)
          ? engine.insertFileNameFieldInCell(pos.sectionIndex, pos.parentParaIndex!, pos.controlIndex!, pos.cellIndex!, pos.cellParaIndex!, pos.charOffset, pos.isTextBox === true, editableInFormMode, text)
          : engine.insertFileNameField(pos.sectionIndex, pos.paragraphIndex, pos.charOffset, editableInFormMode, text);
        const result = JSON.parse(raw) as { ok?: boolean; charOffset?: number };
        if (result.ok !== true) throw new Error('insertFileNameField not ok');
        return { ...pos, charOffset: result.charOffset ?? pos.charOffset };
      },
    });
  } catch (err) {
    // The engine refuses a place inside another field or where one starts.
    console.warn('[insert:file-name] 파일 이름을 넣지 못했습니다:', err);
    showToast({ message: '이 자리에는 파일 이름을 넣을 수 없습니다.' });
    return false;
  }
  ih.focus();
  return true;
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className?: string, text?: string): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

/** The 파일 이름 넣기 dialog: 형식 (파일 이름만, 경로 포함), 양식 모드에서 편집 가능 and the official button 넣기. */
export class FileNameDialog extends ModalDialog {
  private editable!: HTMLInputElement;

  constructor(private readonly services: CommandServices) {
    super('파일 이름 넣기', 340);
  }

  protected createBody(): HTMLElement {
    const body = el('div');
    const format = el('div', 'dialog-section');
    format.appendChild(el('div', 'dialog-section-title', '형식'));
    const group = el('div', 'dialog-radio-group');
    for (const [value, label] of [['name', '파일 이름만'], ['path', '경로 포함']] as const) {
      const item = el('label');
      const radio = el('input');
      radio.type = 'radio';
      radio.name = 'file-name-format';
      radio.value = value;
      radio.checked = value === 'name';
      if (value === 'path') {
        radio.disabled = true;
        item.title = '이 창은 파일이 있는 폴더를 알지 못해 파일 이름만 넣을 수 있습니다.';
      }
      item.append(radio, el('span', undefined, label));
      group.appendChild(item);
    }
    format.appendChild(group);
    body.appendChild(format);

    const row = el('div', 'dialog-row');
    const wrap = el('label', 'dialog-checkbox');
    this.editable = el('input');
    this.editable.type = 'checkbox';
    wrap.append(this.editable, el('span', undefined, '양식 모드에서 편집 가능'));
    row.appendChild(wrap);
    body.appendChild(row);
    return body;
  }

  override show(): void {
    super.show();
    // The official button of this dialog is 넣기.
    const confirm = this.dialog.querySelector('.dialog-btn-primary');
    if (confirm) confirm.textContent = '넣기';
  }

  protected onConfirm(): boolean {
    return insertFileName(this.services, this.editable.checked);
  }
}

export const fileNameCommand: CommandDef = {
  id: FILE_NAME_COMMAND_ID,
  label: '파일 이름 넣기',
  opensDialog: true,
  canExecute: (ctx) => ctx.hasDocument && ctx.isEditable && !ctx.isFormMode,
  execute(services) {
    new FileNameDialog(services).show();
  },
};
