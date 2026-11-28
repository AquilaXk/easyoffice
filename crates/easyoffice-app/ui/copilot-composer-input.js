// W3C CSSOM View(`scrollHeight`) 및 CSS Box Model(`lineHeight`, 상하 안쪽 여백) 기반 입력칸 자동 높이 조절.
// `minRows`~`maxRows` 범위의 CSS 픽셀 높이로 맞춘다(PD-388 작성기 치수 준수).

(function (host) {
  "use strict";

  /**
   * 입력칸 높이를 내용에 맞추되 `minRows`줄 이상 `maxRows`줄 이하로 둔다. 레이아웃이 없는 환경(`scrollHeight` 0)에서는 높이를 건드리지 않는다.
   * 최대 줄을 넘는 내용은 입력칸 안에서 스크롤한다.
   */
  function fitTextareaHeight(textarea, { minRows = 1, maxRows = 5 } = {}) {
    const view = textarea.ownerDocument?.defaultView;
    textarea.style.height = "auto";
    const computed = view?.getComputedStyle?.(textarea);
    const linePx = Number.parseFloat(computed?.lineHeight);
    const padY = (Number.parseFloat(computed?.paddingTop) || 0) + (Number.parseFloat(computed?.paddingBottom) || 0);
    const contentPx = Number(textarea.scrollHeight) || 0;
    if (!(contentPx > 0) || !(linePx > 0)) return;
    const minPx = linePx * minRows + padY;
    const maxPx = linePx * maxRows + padY;
    const clampedPx = Math.min(maxPx, Math.max(minPx, contentPx));
    textarea.style.height = `${clampedPx}px`;
  }

  host.__EASYOFFICE_COPILOT_COMPOSER_INPUT__ = { fitTextareaHeight };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
