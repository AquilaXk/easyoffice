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
  [{ key: 'insert', ctrl: true }, 'format:outline-toggle'],
  [{ key: 'enter', ctrl: true, alt: true }, 'page:column-def-break'],
  [{ key: 'delete', ctrl: true, shift: true }, 'format:toggle-bullet'],
];

/** Upstream binds Ctrl+Alt+Enter to 다단 설정; the official key of that chord is 다단 설정 나누기 (PD-459) and 다단 설정 has none. */
const REMOVALS: readonly [ShortcutDef, string][] = [[{ key: 'enter', ctrl: true, alt: true }, 'page:col-settings']];

/** Official two-key chords added by EasyOffice (PD-431): Ctrl+N,P (and browser-safe Ctrl+M,P) -> page:page-number. */
export const OFFICIAL_CHORD_MAP: Readonly<Record<string, string>> = {
  P: 'page:page-number',
};
/**
 * Ctrl+N chords with no Ctrl+M twin here: upstream's own Ctrl+M,A and Ctrl+M,Z (표 나누기, 표 붙이기) already run, so only the
 * official Ctrl+N prefix is new (PD-447).
 */
export const OFFICIAL_CHORD_MAP_N: Readonly<Record<string, string>> = {
  A: 'table:split',
  Z: 'table:attach',
};
/**
 * The Ctrl+K chords of the official menus. EasyOffice owns the whole Ctrl+K prefix (PD-447): upstream's own Ctrl+K handler would stay
 * armed after a chord this table consumed and turn the next typed H, B or N into a command, so the three chords it has (하이퍼링크,
 * 책갈피, 문단 번호 모양) are here too, with 필드 입력 (Ctrl+K,E) that upstream shows but never bound.
 */
export const OFFICIAL_CHORD_MAP_K: Readonly<Record<string, string>> = {
  H: 'insert:hyperlink',
  B: 'insert:bookmark',
  N: 'format:para-num-shape',
  E: 'insert:field',
  D: 'insert:date-string',
  C: 'insert:date-code',
  F: 'insert:date-format',
  O: 'format:outline-shape',
};
const CHORDS_BY_PREFIX: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  N: { ...OFFICIAL_CHORD_MAP, ...OFFICIAL_CHORD_MAP_N },
  M: OFFICIAL_CHORD_MAP,
  K: OFFICIAL_CHORD_MAP_K,
};
/** The prefixes whose key the page must keep from the browser and from upstream's own chord handler. */
export const OWNED_CHORD_PREFIXES: ReadonlySet<string> = new Set(['N', 'K']);
const CHORD_TIMEOUT_MS = 1500;

/** Key labels of the registry (what the menu items show), by command id. */
export const OFFICIAL_SHORTCUT_LABELS: Readonly<Record<string, string>> = {
  'insert:symbols': 'Ctrl+F10',
  'insert:hyperlink': 'Ctrl+K,H',
  'insert:field': 'Ctrl+K,E',
  'table:insert-row-col': 'Alt+Insert',
  'table:split': 'Ctrl+N,A',
  'table:attach': 'Ctrl+N,Z',
  'page:page-number': 'Ctrl+N,P',
  'page:section-break': 'Alt+Shift+Enter',
  'page:column-def-break': 'Ctrl+Alt+Enter',
  'page:col-settings': '',
  'format:toggle-bullet': 'Shift+Ctrl+Delete',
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
  for (const [def, command] of REMOVALS) {
    const at = shortcuts.findIndex(([existing, id]) => id === command && sameKey(existing, def));
    if (at >= 0) shortcuts.splice(at, 1);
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
 * Stateful chord recognizer for `Ctrl+N,P` (and `Ctrl+M,P`, matching upstream's Ctrl+M alias for browser-reserved Ctrl+N),
 * `Ctrl+N,A` / `Ctrl+N,Z` and the `Ctrl+K,x` chords (PD-447).
 * Returns the matched command id on the second key, `'arm'` on the chord prefix, or `null` otherwise.
 */
export function createOfficialChordMatcher(now: () => number = () => Date.now()) {
  let armedUntil = 0;
  let prefix = '';
  return {
    feed(event: ShellKeyEvent): 'arm' | string | null {
      if (event.isComposing) return null;
      const key = physicalLatinKey(event);
      const t = now();
      if (armedUntil > 0 && t <= armedUntil) {
        armedUntil = 0;
        const secondKey = key && /^[A-Z]$/.test(key) ? key : /^Key([A-Z])$/.exec(String(event.code || ''))?.[1] ?? null;
        if (secondKey && !event.altKey && !event.metaKey) {
          const cmd = CHORDS_BY_PREFIX[prefix]?.[secondKey];
          if (cmd) return cmd;
        }
        return null;
      }
      armedUntil = 0;
      const ctrlOnly = (event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey;
      if (ctrlOnly && key !== null && Object.hasOwn(CHORDS_BY_PREFIX, key)) {
        prefix = key;
        armedUntil = t + CHORD_TIMEOUT_MS;
        return 'arm';
      }
      return null;
    },
    /** The prefix that the last `'arm'` armed ('N', 'M' or 'K'). */
    armedPrefix(): string {
      return prefix;
    },
    reset(): void {
      armedUntil = 0;
    },
  };
}
