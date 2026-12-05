// EasyOffice: 쪽 > 다단 설정 나누기 (Ctrl+Alt+Enter, PD-459). The official command starts a new column definition at the caret that is
// independent of the one before it (help page 다단 설정 나누기, no dialog). The engine call is the local rhwp patch `insertColumnDefBreak`
// (the paragraph that follows the caret starts with a new column definition of the shape in use; the paragraph header carries the
// multi-column break bit of the HWP format). Not in a table, a header, a footer or a footnote (a caret space of its own), and not where a
// break or a definition already stands (the engine refuses and says so).
import { showToast } from '@/ui/toast';
import type { CommandDef } from '@/command/types';
import type { WasmBridge } from '@/core/wasm-bridge';

export const COLUMN_DEF_BREAK_COMMAND_ID = 'page:column-def-break';

interface ColumnDefBreakEngine {
  insertColumnDefBreak(section: number, paragraph: number, charOffset: number): string;
}

const engineOf = (wasm: WasmBridge): ColumnDefBreakEngine =>
  (wasm as unknown as { doc: ColumnDefBreakEngine | null }).doc as ColumnDefBreakEngine;

export const columnDefBreakCommand: CommandDef = {
  id: COLUMN_DEF_BREAK_COMMAND_ID,
  label: '다단 설정 나누기',
  canExecute: (ctx) => ctx.hasDocument && ctx.isEditable && !ctx.inTable,
  execute(services) {
    const ih = services.getInputHandler();
    if (!ih) return;
    if (ih.isInSeparateCaretSpace()) {
      showToast({ message: '머리말·꼬리말·각주 안에는 다단 설정 나누기를 넣을 수 없습니다.' });
      return;
    }
    const pos = ih.getPosition();
    try {
      ih.executeOperation({
        kind: 'snapshot',
        operationType: 'insertColumnDefBreak',
        operation: (wasm) => {
          const result = JSON.parse(engineOf(wasm).insertColumnDefBreak(pos.sectionIndex, pos.paragraphIndex, pos.charOffset)) as {
            ok?: boolean; para?: number; charOffset?: number;
          };
          if (result.ok !== true) return pos;
          return { sectionIndex: pos.sectionIndex, paragraphIndex: result.para ?? pos.paragraphIndex, charOffset: result.charOffset ?? 0 };
        },
        meta: { actionId: COLUMN_DEF_BREAK_COMMAND_ID, domain: 'page', refresh: 'full', dirtyScope: 'document' },
      });
    } catch (err) {
      console.warn('[page:column-def-break] 다단 설정 나누기 실패:', err);
      showToast({ message: '이미 나누기나 구역·단 정의가 있는 자리에는 다단 설정 나누기를 넣을 수 없습니다.' });
    }
  },
};
