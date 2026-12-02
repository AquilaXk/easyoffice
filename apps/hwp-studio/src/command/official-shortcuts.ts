// EasyOffice extension: the keys and key labels the official 한글 menu pages name (PD-396).
// The upstream editor binds the character table to Alt+F10 and the row/column dialog to Alt+Enter, and writes
// the chords of 하이퍼링크 and 필드 입력 as Ctrl+K+H and Ctrl+K+E. The official menus read Ctrl+F10,
// Alt+Insert (줄/칸 추가하기, with Alt+Delete for 줄/칸 지우기) and Ctrl+K,H / Ctrl+K,E. Only bindings and
// labels change here; every command is the upstream one.
import type { CommandRegistry } from '@/command/registry';
import type { ShortcutDef } from '@/command/shortcut-map';
import { physicalLatinKey, type ShellKeyEvent } from '../embed/shell-shortcuts.ts';

type ShortcutTable = [ShortcutDef, string][];

interface Rebinding {
  readonly command: string;
  readonly from: ShortcutDef;
  readonly to: ShortcutDef;
}

const REBINDINGS: readonly Rebinding[] = [
  { command: 'insert:symbols', from: { key: 'f10', alt: true }, to: { key: 'f10', ctrl: true } },
  { command: 'table:insert-row-col', from: { key: 'enter', alt: true }, to: { key: 'insert', alt: true } },
];

const ADDITIONS: readonly [ShortcutDef, string][] = [
  [{ key: 'enter', alt: true, shift: true }, 'page:section-break'],
];

/** Official two-key chords added by EasyOffice (PD-431): Ctrl+N,P (and browser-safe Ctrl+M,P) -> page:page-number. */
export const OFFICIAL_CHORD_MAP: Readonly<Record<string, string>> = {
  P: 'page:page-number',
};
const CHORD_TIMEOUT_MS = 1500;

/** Key labels of the registry (what the menu items show), by command id. */
export const OFFICIAL_SHORTCUT_LABELS: Readonly<Record<string, string>> = {
  'insert:symbols': 'Ctrl+F10',
  'insert:hyperlink': 'Ctrl+K,H',
  'insert:field': 'Ctrl+K,E',
  'table:insert-row-col': 'Alt+Insert',
  'page:page-number': 'Ctrl+N,P',
  'page:section-break': 'Alt+Shift+Enter',
};

const sameKey = (a: ShortcutDef, b: ShortcutDef): boolean =>
  a.key === b.key && Boolean(a.ctrl) === Boolean(b.ctrl) && Boolean(a.alt) === Boolean(b.alt) && Boolean(a.shift) === Boolean(b.shift);

/** Rebinds the shortcut table in place and rewrites the labels of the registered commands. */
export function applyOfficialShortcuts(shortcuts: ShortcutTable, registry: CommandRegistry): void {
  for (const { command, from, to } of REBINDINGS) {
    const at = shortcuts.findIndex(([def, id]) => id === command && sameKey(def, from));
    if (at >= 0) shortcuts.splice(at, 1);
    shortcuts.push([to, command]);
  }
  for (const [def, command] of ADDITIONS) {
    if (!shortcuts.some(([existing, id]) => id === command && sameKey(existing, def))) {
      shortcuts.push([def, command]);
    }
  }
  for (const [id, shortcutLabel] of Object.entries(OFFICIAL_SHORTCUT_LABELS)) {
    const command = registry.get(id);
    if (command) registry.register({ ...command, shortcutLabel });
  }
}

/**
 * Stateful chord recognizer for `Ctrl+N,P` (and `Ctrl+M,P`, matching upstream's Ctrl+M alias for browser-reserved Ctrl+N).
 * Returns the matched command id on the second key, `'arm'` on the chord prefix, or `null` otherwise.
 */
export function createOfficialChordMatcher(now: () => number = () => Date.now()) {
  let armedUntil = 0;
  return {
    feed(event: ShellKeyEvent): 'arm' | string | null {
      if (event.isComposing) return null;
      const key = physicalLatinKey(event);
      const t = now();
      if (armedUntil > 0 && t <= armedUntil) {
        armedUntil = 0;
        const secondKey = key && /^[A-Z]$/.test(key) ? key : /^Key([A-Z])$/.exec(String(event.code || ''))?.[1] ?? null;
        if (secondKey && !event.altKey && !event.metaKey) {
          const cmd = OFFICIAL_CHORD_MAP[secondKey];
          if (cmd) return cmd;
        }
        return null;
      }
      armedUntil = 0;
      const ctrlOnly = (event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey;
      if (ctrlOnly && (key === 'N' || key === 'M')) {
        armedUntil = t + CHORD_TIMEOUT_MS;
        return 'arm';
      }
      return null;
    },
    reset(): void {
      armedUntil = 0;
    },
  };
}
