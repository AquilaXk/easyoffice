// EasyOffice: 쪽 > 구역 나누기 (PD-403). The engine call is the reference editor's WASM `splitSection` (rhwp 0.9, MIT):
// it splits the body at the caret like the official 구역 나누기 (the new section keeps the section and column
// definitions and starts on a new page). The editor has no command for it; this one runs it the way `page:break` runs
// the page break. The official command has no dialog.
import type { CommandDef } from '@/command/types';
import type { WasmBridge } from '@/core/wasm-bridge';

export const SECTION_BREAK_COMMAND_ID = 'page:section-break';

interface SplitSectionEngine {
  splitSection(section: number, paragraph: number, charOffset: number): string;
}

const engineOf = (wasm: WasmBridge): SplitSectionEngine =>
  (wasm as unknown as { doc: SplitSectionEngine | null }).doc as SplitSectionEngine;

export const sectionBreakCommand: CommandDef = {
  id: SECTION_BREAK_COMMAND_ID,
  label: '구역 나누기',
  canExecute: (ctx) => ctx.hasDocument && ctx.isEditable && !ctx.inTable,
  execute(services) {
    const ih = services.getInputHandler();
    if (!ih) return;
    const pos = ih.getPosition();
    try {
      ih.executeOperation({
        kind: 'snapshot',
        operationType: 'splitSection',
        operation: (wasm) => {
          const result = JSON.parse(engineOf(wasm).splitSection(pos.sectionIndex, pos.paragraphIndex, pos.charOffset)) as {
            ok?: boolean; section?: number; para?: number; charOffset?: number;
          };
          if (result.ok !== true) return pos;
          return { sectionIndex: result.section ?? pos.sectionIndex + 1, paragraphIndex: result.para ?? 0, charOffset: result.charOffset ?? 0 };
        },
        meta: { actionId: SECTION_BREAK_COMMAND_ID, domain: 'page', refresh: 'full', dirtyScope: 'document' },
      });
    } catch (err) {
      console.warn('[page:section-break] 구역 나누기 실패:', err);
    }
  },
};
