// EasyOffice extension: the editor's 파일 menu is made of shell commands. The shell owns
// documents and windows (new, open, recent, save, save as, print, close), so the editor only forwards the
// command name over the embed port; the shell re-checks it against its own whitelist. The shell also
// pushes its theme and a recent-documents list (opaque id + display name, never a path) into the
// editor (`setShellContext`), so the window has one menu row and one theme.

export const SHELL_COMMAND_REASON = 'shell_command' as const;
export const SHELL_TOOLBAR_LABELS_REASON = 'shell_toolbar_labels' as const;
export const SHELL_COMMANDS = [
  'new',
  'open',
  'recent',
  'recent-dialog',
  'save',
  'save-as',
  'export-pdf',
  'print-preview',
  'print',
  'close',
  'about',
  'theme-system',
  'theme-light',
  'theme-dark',
  'theme-toggle',
] as const;
export type ShellCommand = (typeof SHELL_COMMANDS)[number];
export const SHELL_THEMES = ['light', 'dark', 'system'] as const;
export type ShellTheme = (typeof SHELL_THEMES)[number];
export const SHELL_SAVE_FORMATS = ['hwp', 'hwpx'] as const;
const SHELL_COMMAND_SET: ReadonlySet<string> = new Set<string>(SHELL_COMMANDS);
const SHELL_THEME_SET: ReadonlySet<string> = new Set<string>(SHELL_THEMES);
const SHELL_SAVE_FORMAT_SET: ReadonlySet<string> = new Set<string>(SHELL_SAVE_FORMATS);
const ID_PATTERN = /^[A-Za-z0-9_-]{1,64}$/;
const MAX_RECENTS = 10;
const MAX_NAME_LENGTH = 200;

export interface ShellRecent {
  id: string;
  name: string;
}

export interface ShellContext {
  theme: ShellTheme | null;
  recents: ShellRecent[] | null;
  /** Whether the shell can export a searchable PDF (desktop app only); null = not stated. */
  pdfExport: boolean | null;
  /** Whether toolbar button text labels are shown in the outer shell; null = not stated. */
  toolbarLabels: boolean | null;
}

export interface ShellCommandPayload {
  schemaVersion: 1;
  reason: typeof SHELL_COMMAND_REASON;
  command: ShellCommand;
  id?: string;
  format?: (typeof SHELL_SAVE_FORMATS)[number];
}

export function isShellTheme(value: unknown): value is ShellTheme {
  return typeof value === 'string' && SHELL_THEME_SET.has(value);
}

/** Theme named in the frame URL (first paint), if valid. */
export function parseShellTheme(search: string): ShellTheme | null {
  const value = new URLSearchParams(search).get('theme');
  return isShellTheme(value) ? value : null;
}

/** Toolbar-label preference named in the frame URL (first paint), if stated. */
export function parseShellToolbarLabels(search: string): boolean | null {
  const value = new URLSearchParams(search).get('toolbarLabels');
  if (value === 'hidden') return false;
  if (value === 'shown') return true;
  return null;
}

/**
 * Whether the shell draws the menu bar natively (macOS desktop app) and the frame URL says `nativeMenu=1`.
 * The official menu is one bar, so the editor hides its own then; everywhere else it is the window's menu.
 */
export function parseShellNativeMenu(search: string): boolean {
  return new URLSearchParams(search).get('nativeMenu') === '1';
}

/** Validates what the shell pushed; anything malformed is dropped rather than applied. */
export function sanitizeShellContext(raw: unknown): ShellContext {
  const params = raw && typeof raw === 'object' ? (raw as Record<string, unknown>) : {};
  let recents: ShellRecent[] | null = null;
  if (Array.isArray(params.recents)) {
    recents = [];
    for (const item of params.recents.slice(0, MAX_RECENTS)) {
      const entry = item as Record<string, unknown> | null;
      if (!entry || typeof entry.id !== 'string' || !ID_PATTERN.test(entry.id)) continue;
      if (typeof entry.name !== 'string' || entry.name.trim() === '') continue;
      recents.push({ id: entry.id, name: entry.name.slice(0, MAX_NAME_LENGTH) });
    }
  }
  const pdfExport = typeof params.pdfExport === 'boolean' ? params.pdfExport : null;
  const toolbarLabels = typeof params.toolbarLabels === 'boolean' ? params.toolbarLabels : null;
  return { theme: isShellTheme(params.theme) ? params.theme : null, recents, pdfExport, toolbarLabels };
}

export type ShellCommandSink = (payload: ShellCommandPayload) => void;

/** Holds the embed port's event listeners and delivers menu commands to them. */
export function createShellCommandRelay() {
  const sinks = new Set<ShellCommandSink>();
  return {
    add(sink: ShellCommandSink): () => void {
      sinks.add(sink);
      return () => {
        sinks.delete(sink);
      };
    },
    hasListener: () => sinks.size > 0,
    forward(payload: ShellCommandPayload): void {
      for (const sink of sinks) sink(payload);
    },
  };
}

/** The command a menu item stands for, or null when it names none of the whitelisted commands. */
export function payloadForItem(item: { dataset: DOMStringMap }): ShellCommandPayload | null {
  const command = item.dataset.shellCmd;
  if (!command || !SHELL_COMMAND_SET.has(command)) return null;
  const payload: ShellCommandPayload = {
    schemaVersion: 1,
    reason: SHELL_COMMAND_REASON,
    command: command as ShellCommand,
  };
  if (command === 'recent') {
    const id = item.dataset.shellId ?? '';
    if (!ID_PATTERN.test(id)) return null;
    payload.id = id;
  }
  if (command === 'save-as') {
    const format = item.dataset.shellFormat ?? 'hwp';
    if (!SHELL_SAVE_FORMAT_SET.has(format)) return null;
    payload.format = format as (typeof SHELL_SAVE_FORMATS)[number];
  }
  return payload;
}

/** Fills the recent-documents submenu with the shell's list (text only, never markup). */
export function renderShellRecents(panel: HTMLElement, recents: readonly ShellRecent[]): void {
  panel.replaceChildren();
  const make = (label: string, disabled: boolean): HTMLElement => {
    const item = document.createElement('div');
    item.className = disabled ? 'md-item disabled' : 'md-item';
    const icon = document.createElement('span');
    icon.className = 'md-icon';
    const text = document.createElement('span');
    text.className = 'md-label';
    text.textContent = label;
    item.append(icon, text);
    return item;
  };
  if (recents.length === 0) {
    panel.append(make('최근 작업 문서가 없습니다', true));
  } else {
    for (const entry of recents) {
      const item = make(entry.name, false);
      item.dataset.shellCmd = 'recent';
      item.dataset.shellId = entry.id;
      item.title = entry.name;
      panel.append(item);
    }
  }
  const sep = document.createElement('div');
  sep.className = 'md-sep';
  sep.setAttribute?.('role', 'separator');
  const more = document.createElement('button');
  more.type = 'button';
  more.className = 'md-item';
  more.dataset.shellCmd = 'recent-dialog';
  more.setAttribute?.('role', 'menuitem');
  const moreIcon = document.createElement('span');
  moreIcon.className = 'md-icon';
  const moreLabel = document.createElement('span');
  moreLabel.className = 'md-label';
  moreLabel.textContent = '최근 문서 목록…';
  const moreShortcut = document.createElement('span');
  moreShortcut.className = 'md-shortcut';
  moreShortcut.textContent = 'Ctrl+Alt+O';
  more.append(moreIcon, moreLabel, moreShortcut);
  panel.append(sep, more);
}

/** Wires the 파일 menu items (`data-shell-cmd`) to the relay and closes the menu after a click. */
export function installShellMenu(menuBar: HTMLElement, relay: ReturnType<typeof createShellCommandRelay>): void {
  menuBar.addEventListener('click', (event) => {
    const target = (event.target as HTMLElement | null)?.closest<HTMLElement>('[data-shell-cmd]');
    if (!target || target.classList.contains('disabled')) return;
    const payload = payloadForItem(target);
    if (payload && relay.hasListener()) relay.forward(payload);
    // The editor's menu bar closes on a mousedown outside itself.
    document.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
  });
}
