// EasyOffice: the choices and the engine calls of 쪽 > 쪽 번호 매기기 (PD-403), apart from the dialog so that a test can load them.
// The engine calls are the reference editor's WASM `setPageNumberPosition` and `getPageNumberPosition` (rhwp 0.9, MIT).
import type { WasmBridge } from '@/core/wasm-bridge';

/** The engine's page number calls (the bridge has no wrapper for them; `doc` is the bridge's WASM document). */
interface PageNumberEngine {
  setPageNumberPosition(section: number, position: number, format: number, dash: boolean): string;
  getPageNumberPosition(section: number): string;
}

/** 0 is "no page number" in the engine; the dialog offers the ten positions of the official page. */
export type PageNumberPosition = 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10;

/** The positions on each page: the engine's code and the official wording (각 쪽의 ...). */
export const EVERY_PAGE_POSITIONS: ReadonlyArray<readonly [PageNumberPosition, string]> = [
  [1, '왼쪽 위'],
  [2, '가운데 위'],
  [3, '오른쪽 위'],
  [4, '왼쪽 아래'],
  [5, '가운데 아래'],
  [6, '오른쪽 아래'],
];
/** The positions that depend on odd and even pages (홀짝수 쪽의 ...); the engine counts 바깥쪽 위·아래 before 안쪽 위·아래. */
export const ODD_EVEN_POSITIONS: ReadonlyArray<readonly [PageNumberPosition, string]> = [
  [7, '바깥쪽 위'],
  [9, '안쪽 위'],
  [8, '바깥쪽 아래'],
  [10, '안쪽 아래'],
];

/** 번호 모양: the engine's format code (HWP 5.0 table 134) and a sample of the first numbers. */
export const NUMBER_FORMATS: ReadonlyArray<readonly [number, string]> = [
  [0, '1, 2, 3'],
  [1, '①, ②, ③'],
  [2, 'I, II, III'],
  [3, 'i, ii, iii'],
  [4, 'A, B, C'],
  [5, 'a, b, c'],
  [6, 'Ⓐ, Ⓑ, Ⓒ'],
  [7, 'ⓐ, ⓑ, ⓒ'],
  [8, '가, 나, 다'],
  [9, '㉮, ㉯, ㉰'],
  [10, 'ㄱ, ㄴ, ㄷ'],
  [11, '㉠, ㉡, ㉢'],
  [12, '일, 이, 삼'],
  [13, '一, 二, 三'],
  [14, '㊀, ㊁, ㊂'],
  [15, '갑, 을, 병'],
  [16, '甲, 乙, 丙'],
];

export const DEFAULT_POSITION: PageNumberPosition = 5;
export const DEFAULT_FORMAT = 0;
export const START_NUMBER_MAX = 65535;

export interface PageNumberSetting {
  position: PageNumberPosition;
  format: number;
  dash: boolean;
}

const engineOf = (wasm: WasmBridge): PageNumberEngine =>
  (wasm as unknown as { doc: PageNumberEngine | null }).doc as PageNumberEngine;

/** What the section has now; the dialog's defaults when it has no page number control. */
export function readPageNumber(wasm: WasmBridge, section: number): PageNumberSetting {
  const read = JSON.parse(engineOf(wasm).getPageNumberPosition(section)) as {
    exists?: boolean; position?: number; format?: number; dash?: boolean;
  };
  if (!read.exists || !read.position) return { position: DEFAULT_POSITION, format: DEFAULT_FORMAT, dash: false };
  return { position: read.position as PageNumberPosition, format: read.format ?? DEFAULT_FORMAT, dash: read.dash === true };
}

export function writePageNumber(wasm: WasmBridge, section: number, setting: PageNumberSetting): void {
  const result = JSON.parse(engineOf(wasm).setPageNumberPosition(section, setting.position, setting.format, setting.dash)) as { ok?: boolean };
  if (result.ok !== true) throw new Error('쪽 번호 매기기를 적용하지 못했습니다.');
}
