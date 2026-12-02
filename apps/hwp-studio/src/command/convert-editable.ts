// EasyOffice: 보안 ▸ 배포용 문서 편집 (PD-431). Invokes the engine's `convertToEditable()` on the
// loaded HWP/HWPX document and returns the editor to normal edit mode so view-only/distribution
// documents can be edited intentionally.
import type { CommandDef } from '@/command/types';
import type { WasmBridge } from '@/core/wasm-bridge';

export const CONVERT_EDITABLE_COMMAND_ID = 'file:convert-editable';

interface EditableEngine {
  convertToEditable?: () => void;
}

const engineOf = (wasm: WasmBridge): EditableEngine | null =>
  (wasm as unknown as { doc: EditableEngine | null }).doc;

export const convertEditableCommand: CommandDef = {
  id: CONVERT_EDITABLE_COMMAND_ID,
  label: '배포용 문서 편집',
  canExecute: (ctx) => ctx.hasDocument,
  execute(services) {
    const doc = engineOf(services.wasm);
    if (!doc || typeof doc.convertToEditable !== 'function') return;
    try {
      doc.convertToEditable();
      services.setEditMode('normal');
      services.documentState.markDirty('convert-editable');
      services.refreshDocumentStatus();
    } catch (err) {
      console.warn('[file:convert-editable] 배포용 문서 편집 전환 실패:', err);
    }
  },
};
