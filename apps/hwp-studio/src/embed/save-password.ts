// EasyOffice: 보안 ▸ 문서 암호 설정 (PD-396). The dialog is the reference editor's own save-password dialog
// (rhwp-studio `ui/hwp-password-dialog.ts` `showHwpSavePasswordDialog`, MIT) and the export is its WASM
// `exportHwpWithPassword` / `exportHwpxWithPassword` (HWP 5.0 EncryptVersion 4, ODF AES-256-CBC HWPX). The editor
// has no file system here: the shell saves, so the shell asks this frame for the bytes (`exportHwpProtected`,
// `exportHwpxProtected`) and checks them with `verifyProtectedBytes`. main.ts passes the dialog in.
//
// The password is typed in this frame, kept in one closure variable and used only by the export and the check.
// It is never returned, stored, logged, put in an error message or sent over the embed port; the shell learns
// only whether a password is set (`passwordSet`). It belongs to the document it was set for: a new, replaced or
// opened document (a new `documentGeneration` of the bridge) drops it, and a creation that failed does not.
import type { CommandDef } from '@/command/types';
import type { WasmBridge } from '@/core/wasm-bridge';

export const SET_DOCUMENT_PASSWORD_COMMAND_ID = 'file:set-password';
export const CLEAR_DOCUMENT_PASSWORD_COMMAND_ID = 'file:clear-password';
export const CHANGE_DOCUMENT_PASSWORD_COMMAND_ID = 'file:change-password';

/** The official bounds of a new password (help page 문서 암호 변경 및 해제): at least 5 and at most 44 characters. */
export const PASSWORD_MIN_CHARS = 5;
export const PASSWORD_MAX_CHARS = 44;

/**
 * What the 문서 암호 변경 및 해제 dialog hands over: 암호 변경 (현재 암호, 새 암호, 암호 확인) or 암호 해제 (현재 암호).
 * `current` is null when the dialog did not ask for it (see `PasswordChangeOptions.askCurrent`).
 */
export type PasswordChange =
  | { readonly kind: 'change'; readonly current: string | null; readonly next: string; readonly confirm: string }
  | { readonly kind: 'clear'; readonly current: string | null };

export interface PasswordChangeOptions {
  /**
   * True when this frame knows the document's password (it was set here, so the current one can be checked). A document that was
   * opened with its password does not keep it (password-open.ts), and the open already proved it, so the dialog does not ask again.
   */
  readonly askCurrent: boolean;
  /** The message to show and keep the dialog open for, or null when the request is acceptable. Never repeats a password. */
  readonly validate: (request: PasswordChange) => string | null;
}

const WRONG_CURRENT_MESSAGE = '현재 암호가 맞지 않습니다.';
const TOO_SHORT_MESSAGE = `새 암호는 ${PASSWORD_MIN_CHARS}자 이상이어야 합니다.`;
const TOO_LONG_MESSAGE = `새 암호는 ${PASSWORD_MAX_CHARS}자까지입니다.`;
const MISMATCH_MESSAGE = '새 암호와 암호 확인이 같지 않습니다.';

/** The check of a request against the password this frame holds (null when it holds none). */
export function checkPasswordChange(request: PasswordChange, held: string | null): string | null {
  if (held !== null && request.current !== held) return WRONG_CURRENT_MESSAGE;
  if (request.kind === 'clear') return null;
  if (request.next.length < PASSWORD_MIN_CHARS) return TOO_SHORT_MESSAGE;
  if (request.next.length > PASSWORD_MAX_CHARS) return TOO_LONG_MESSAGE;
  return request.next === request.confirm ? null : MISMATCH_MESSAGE;
}

const NOT_SET_MESSAGE = '문서 암호가 설정되어 있지 않습니다.';
// The engine's own message may repeat what it was given, so the real one is never passed on.
const EXPORT_FAILED_MESSAGE = '암호 문서를 만들지 못했습니다.';
const VERIFY_FAILED_MESSAGE = '암호 문서를 다시 열지 못했습니다.';
const OPENS_WITHOUT_PASSWORD_MESSAGE = '암호 문서가 암호 없이도 열립니다.';

export type ProtectedFormat = 'hwp' | 'hwpx';

/** What the check needs of a document the engine opened (its `HwpDocument`). */
export interface ProtectedProbe {
  pageCount(): number;
  getSourceFormat(): string;
  free(): void;
}

/** The part of the bridge a password belongs to. */
type DocumentBridge = Pick<WasmBridge, 'documentGeneration'>;

export interface SavePassword {
  readonly command: CommandDef;
  readonly clearCommand: CommandDef;
  readonly changeCommand: CommandDef;
  isSet(wasm: DocumentBridge): boolean;
  clear(): void;
  exportBytes(wasm: WasmBridge, format: ProtectedFormat): Uint8Array;
  /**
   * Reads `data` back with the password (`open`) and requires that it does not open without one
   * (`openPlain` must throw): a file that opens without the password is not protected.
   */
  verifyBytes(
    wasm: DocumentBridge,
    data: Uint8Array,
    open: (data: Uint8Array, password: string) => ProtectedProbe,
    openPlain: (data: Uint8Array) => ProtectedProbe,
  ): { ok: true; pageCount: number; format: string };
}

/**
 * `ask` is the reference editor's `showHwpSavePasswordDialog` (main.ts passes it): it takes the file name and
 * answers the new password once it was typed twice, or null when the dialog was closed. `onSet` runs after a
 * password was set (main.ts tells the shell, which drops its plain autosave copy at once).
 */
export function createSavePassword(
  ask: (fileName: string) => Promise<string | null>,
  onSet: () => void = () => {},
  onClear: () => void = () => {},
  hasOpenedProtection: () => boolean = () => false,
  getGeneration?: () => number,
  askChange: (options: PasswordChangeOptions) => Promise<PasswordChange | null> = () => Promise.resolve(null),
): SavePassword {
  let held: { password: string; generation: number } | null = null;

  const hasCurrentHeld = (): boolean => {
    if (held === null) return false;
    if (getGeneration && held.generation !== getGeneration()) {
      held = null;
      return false;
    }
    return true;
  };

  const passwordOf = (wasm: DocumentBridge): string | null => {
    if (held !== null && held.generation !== wasm.documentGeneration) held = null;
    return held === null ? null : held.password;
  };
  const requirePassword = (wasm: DocumentBridge): string => {
    const password = passwordOf(wasm);
    if (password === null) throw new Error(NOT_SET_MESSAGE);
    return password;
  };

  const command: CommandDef = {
    id: SET_DOCUMENT_PASSWORD_COMMAND_ID,
    label: '문서 암호 설정…',
    opensDialog: true,
    canExecute: (ctx) => ctx.hasDocument,
    async execute(services) {
      const generation = services.wasm.documentGeneration;
      const next = await ask(services.wasm.fileName);
      // A document opened or created while the dialog was up is not the one the password was typed for.
      if (next === null || services.wasm.documentGeneration !== generation) return;
      held = { password: next, generation };
      // The file written next differs from the one on disk, so the document counts as changed.
      services.documentState.markDirty('document-password');
      onSet();
    },
  };

  const clearCommand: CommandDef = {
    id: CLEAR_DOCUMENT_PASSWORD_COMMAND_ID,
    label: '문서 암호 해제',
    canExecute: (ctx) => ctx.hasDocument && (hasCurrentHeld() || hasOpenedProtection()),
    execute(services) {
      const wasProtected = passwordOf(services.wasm) !== null || services.wasm.requiresPasswordForSave;
      held = null;
      services.wasm.requiresPasswordForSave = false;
      if (wasProtected) {
        services.documentState.markDirty('document-password');
        onClear();
      }
    },
  };

  // 보안 ▸ 문서 암호 변경 및 해제: 암호 변경 keeps the new password the way 문서 암호 설정 does, 암호 해제 is the clear command.
  const changeCommand: CommandDef = {
    id: CHANGE_DOCUMENT_PASSWORD_COMMAND_ID,
    label: '문서 암호 변경 및 해제…',
    opensDialog: true,
    canExecute: clearCommand.canExecute,
    async execute(services) {
      const generation = services.wasm.documentGeneration;
      const request = await askChange({
        askCurrent: hasCurrentHeld(),
        validate: (candidate) => checkPasswordChange(candidate, passwordOf(services.wasm)),
      });
      // The dialog checks before it closes; this is the check of whatever answered, so a request that skipped it changes nothing.
      // A document replaced while the dialog was up is left alone too.
      if (request === null || services.wasm.documentGeneration !== generation) return;
      if (checkPasswordChange(request, passwordOf(services.wasm)) !== null) return;
      if (request.kind === 'clear') {
        clearCommand.execute(services);
        return;
      }
      held = { password: request.next, generation };
      services.documentState.markDirty('document-password');
      onSet();
    },
  };

  return {
    command,
    clearCommand,
    changeCommand,
    isSet: (wasm) => passwordOf(wasm) !== null,
    clear() {
      held = null;
    },
    exportBytes(wasm, format) {
      const secret = requirePassword(wasm);
      try {
        return format === 'hwpx' ? wasm.exportHwpxWithPassword(secret) : wasm.exportHwpWithPassword(secret);
      } catch {
        throw new Error(EXPORT_FAILED_MESSAGE);
      }
    },
    verifyBytes(wasm, data, open, openPlain) {
      const secret = requirePassword(wasm);
      let probe: ProtectedProbe;
      try {
        probe = open(data, secret);
      } catch {
        throw new Error(VERIFY_FAILED_MESSAGE);
      }
      try {
        const verdict = { ok: true as const, pageCount: probe.pageCount(), format: probe.getSourceFormat() };
        if (opensWithoutPassword(data, openPlain)) throw new Error(OPENS_WITHOUT_PASSWORD_MESSAGE);
        return verdict;
      } catch (error) {
        if (error instanceof Error && error.message === OPENS_WITHOUT_PASSWORD_MESSAGE) throw error;
        throw new Error(VERIFY_FAILED_MESSAGE);
      } finally {
        probe.free();
      }
    },
  };
}

function opensWithoutPassword(data: Uint8Array, openPlain: (data: Uint8Array) => ProtectedProbe): boolean {
  try {
    openPlain(data).free();
    return true;
  } catch {
    return false;
  }
}
