// EasyOffice-only module: 보기 > 문서 창 > 가로 눈금자 / 세로 눈금자 (PD-447), the two check items of the official 보기 menu
// (help page [보기] 메뉴, 문서 창). The rulers are the editor's own `Ruler` canvases (#h-ruler, #v-ruler); this only shows or hides them.
// The choice is a window display preference, not part of the document (the HWP and HWPX formats have no field for it), so it is kept
// in localStorage like 도구 상자 라벨 표시, and both rulers are shown at the start. The page-side rules are in eo-overrides.css.
import type { CommandDef } from '@/command/types';

export type RulerAxis = 'h' | 'v';

export const RULER_STORAGE_KEYS: Readonly<Record<RulerAxis, string>> = { h: 'ruler-horizontal', v: 'ruler-vertical' };
export const RULER_COMMAND_IDS: Readonly<Record<RulerAxis, string>> = { h: 'view:h-ruler', v: 'view:v-ruler' };
const DATASET_KEYS: Readonly<Record<RulerAxis, 'rulerH' | 'rulerV'>> = { h: 'rulerH', v: 'rulerV' };
const HIDDEN = 'hidden';
const SHOWN = 'shown';

/** The places this module touches, so it can run against a fake page in tests. */
export interface RulerHost {
  root: { dataset: DOMStringMap };
  menuItems(axis: RulerAxis): Iterable<{ classList: { toggle(name: string, force: boolean): unknown }; setAttribute(name: string, value: string): void }>;
  storage(): { getItem(key: string): string | null; setItem(key: string, value: string): void };
  /** Tells the editor's layout that the editor area changed size (the ruler row or column gave its room back or took it). */
  notifyResize(): void;
}

function browserHost(): RulerHost {
  return {
    root: document.documentElement,
    menuItems: (axis) => document.querySelectorAll(`[data-cmd="${RULER_COMMAND_IDS[axis]}"]`),
    storage: () => localStorage,
    notifyResize: () => { window.dispatchEvent(new Event('resize')); },
  };
}

export function applyRuler(axis: RulerAxis, visible: boolean, host: RulerHost = browserHost()): void {
  host.root.dataset[DATASET_KEYS[axis]] = visible ? SHOWN : HIDDEN;
  for (const item of host.menuItems(axis)) {
    item.classList.toggle('active', visible);
    item.setAttribute('aria-checked', String(visible));
  }
}

/** A ruler is shown unless the stored choice says hidden; an unreadable store means shown. */
export function readRuler(axis: RulerAxis, host: RulerHost = browserHost()): boolean {
  try {
    return host.storage().getItem(RULER_STORAGE_KEYS[axis]) !== HIDDEN;
  } catch {
    return true;
  }
}

export function setRuler(axis: RulerAxis, visible: boolean, host: RulerHost = browserHost()): boolean {
  applyRuler(axis, visible, host);
  try {
    host.storage().setItem(RULER_STORAGE_KEYS[axis], visible ? SHOWN : HIDDEN);
  } catch {
    // Keep the current window usable when storage is unavailable.
  }
  host.notifyResize();
  return visible;
}

export function toggleRuler(axis: RulerAxis, host: RulerHost = browserHost()): boolean {
  return setRuler(axis, host.root.dataset[DATASET_KEYS[axis]] === HIDDEN, host);
}

export function initRulers(host: RulerHost = browserHost()): void {
  for (const axis of ['h', 'v'] as const) applyRuler(axis, readRuler(axis, host), host);
}

const rulerCommand = (axis: RulerAxis, label: string): CommandDef => ({
  id: RULER_COMMAND_IDS[axis],
  label,
  execute() {
    toggleRuler(axis);
  },
});

export const horizontalRulerCommand = rulerCommand('h', '가로 눈금자');
export const verticalRulerCommand = rulerCommand('v', '세로 눈금자');
