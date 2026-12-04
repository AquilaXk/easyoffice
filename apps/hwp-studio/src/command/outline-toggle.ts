// EasyOffice: 서식 > 개요 적용/해제 (PD-452), Ctrl+Insert. The plan is outline-toggle-model.ts; the work is the editor's own
// `applyStyle` (one undo step). Not in a header, footer or footnote, whose caret space is not the body.
import { showToast } from '@/ui/toast';
import type { CommandDef } from '@/command/types';
import { isOutlineStyleName, planOutlineToggle } from './outline-toggle-model.ts';

export const OUTLINE_TOGGLE_COMMAND_ID = 'format:outline-toggle';

export const outlineToggleCommand: CommandDef = {
  id: OUTLINE_TOGGLE_COMMAND_ID,
  label: '개요 적용/해제',
  shortcutLabel: 'Ctrl+Insert',
  canExecute: (ctx) => ctx.hasDocument && ctx.isEditable && !ctx.isFormMode,
  execute(services) {
    const ih = services.getInputHandler();
    if (!ih) return;
    if (ih.isInSeparateCaretSpace()) {
      showToast({ message: '머리말·꼬리말·각주 안에서는 개요를 적용할 수 없습니다.' });
      return;
    }
    const pos = ih.getCursorPosition();
    if ((pos.cellPath?.length ?? 0) > 1) {
      showToast({ message: '표 안의 표에서는 개요를 적용할 수 없습니다.' });
      return;
    }
    const { wasm } = services;
    const style = pos.parentParaIndex !== undefined
      ? wasm.getCellStyleAt(pos.sectionIndex, pos.parentParaIndex, pos.controlIndex!, pos.cellIndex!, pos.cellParaIndex!)
      : wasm.getStyleAt(pos.sectionIndex, pos.paragraphIndex);
    const isOutline = ih.getParaProperties().headType === 'Outline' || isOutlineStyleName(style.name);
    const plan = planOutlineToggle(wasm.getStyleList(), isOutline);
    if ('error' in plan) {
      showToast({ message: plan.error });
      return;
    }
    ih.applyStyle(plan.styleId);
  },
};
