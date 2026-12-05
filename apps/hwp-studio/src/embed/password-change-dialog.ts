// EasyOffice: 보안 ▸ 문서 암호 변경 및 해제 dialog (PD-459). The official dialog (help page 문서 암호 변경 및 해제) lets one choose 암호 변경
// (현재 암호, 새 암호, 암호 확인; the new password has 5 to 44 characters) or 암호 해제 (현재 암호) and ends with 변경 or 해제. Built from the
// editor's own dialog kit like the reference editor's save-password dialog (`ModalDialog`, same password input rules: no autocomplete,
// every field emptied when the dialog closes). The rules and the check of the current password are the ones the command hands over in
// `PasswordChangeOptions`, so an invalid request keeps the dialog open with the message and nothing is stored here.
import { ModalDialog } from '@/ui/dialog';
import { PASSWORD_MAX_CHARS, type PasswordChange, type PasswordChangeOptions } from './save-password.ts';

const CHANGE_LABEL = '변경';
const CLEAR_LABEL = '해제';

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className?: string, text?: string): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

class ChangePasswordDialog extends ModalDialog {
  private changeRadio!: HTMLInputElement;
  private clearRadio!: HTMLInputElement;
  private currentInput: HTMLInputElement | null = null;
  private nextInput!: HTMLInputElement;
  private confirmInput!: HTMLInputElement;
  private error!: HTMLParagraphElement;
  private resolve!: (value: PasswordChange | null) => void;

  constructor(private readonly options: PasswordChangeOptions) {
    super('문서 암호 변경 및 해제', 380);
  }

  protected createBody(): HTMLElement {
    const body = el('div');
    const actions = el('div', 'dialog-section');
    const group = el('div', 'nd-radio-group');
    this.changeRadio = this.radio(group, '암호 변경', true);
    this.clearRadio = this.radio(group, '암호 해제', false);
    actions.appendChild(group);
    body.appendChild(actions);

    const fields = el('div', 'dialog-section');
    if (this.options.askCurrent) this.currentInput = this.passwordRow(fields, '현재 암호');
    this.nextInput = this.passwordRow(fields, '새 암호');
    this.confirmInput = this.passwordRow(fields, '암호 확인');
    body.appendChild(fields);

    this.error = el('p');
    this.error.setAttribute('role', 'alert');
    this.error.hidden = true;
    body.appendChild(this.error);

    const sync = () => {
      const changing = this.changeRadio.checked;
      this.nextInput.disabled = !changing;
      this.confirmInput.disabled = !changing;
      this.setPrimaryLabel(changing ? CHANGE_LABEL : CLEAR_LABEL);
    };
    this.changeRadio.addEventListener('change', sync);
    this.clearRadio.addEventListener('change', sync);
    sync();
    return body;
  }

  private radio(parent: HTMLElement, label: string, checked: boolean): HTMLInputElement {
    const wrap = el('label', 'nd-radio-label');
    const input = el('input');
    input.type = 'radio';
    input.name = 'password-action';
    input.checked = checked;
    wrap.append(input, el('span', undefined, label));
    parent.appendChild(wrap);
    return input;
  }

  private passwordRow(parent: HTMLElement, label: string): HTMLInputElement {
    const row = el('div', 'dialog-row');
    row.appendChild(el('span', 'dialog-label', label));
    const input = el('input', 'dialog-input');
    input.type = 'password';
    // A document password is not an account credential and is not kept here: out of the browser's password manager.
    input.autocomplete = 'off';
    input.maxLength = PASSWORD_MAX_CHARS + 1;
    input.setAttribute('aria-label', label);
    row.appendChild(input);
    parent.appendChild(row);
    return input;
  }

  private setPrimaryLabel(label: string): void {
    const confirm = this.dialog?.querySelector('.dialog-btn-primary');
    if (confirm) confirm.textContent = label;
  }

  private request(): PasswordChange {
    const current = this.currentInput?.value ?? null;
    return this.changeRadio.checked
      ? { kind: 'change', current, next: this.nextInput.value, confirm: this.confirmInput.value }
      : { kind: 'clear', current };
  }

  protected onConfirm(): boolean {
    const request = this.request();
    const message = this.options.validate(request);
    if (message !== null) {
      this.error.textContent = message;
      this.error.hidden = false;
      return false;
    }
    this.resolve(request);
    return true;
  }

  override hide(): void {
    for (const input of [this.currentInput, this.nextInput, this.confirmInput]) if (input) input.value = '';
    this.resolve(null);
    super.hide();
  }

  showAsync(): Promise<PasswordChange | null> {
    return new Promise((resolve) => {
      let resolved = false;
      this.resolve = (value) => {
        if (!resolved) {
          resolved = true;
          resolve(value);
        }
      };
      super.show();
      this.setPrimaryLabel(CHANGE_LABEL);
      this.dialog.setAttribute('role', 'dialog');
      this.dialog.setAttribute('aria-modal', 'true');
      requestAnimationFrame(() => (this.currentInput ?? this.nextInput).focus());
    });
  }
}

export function showChangePasswordDialog(options: PasswordChangeOptions): Promise<PasswordChange | null> {
  return new ChangePasswordDialog(options).showAsync();
}
