(function (host) {
  "use strict";

  // 보기 > 선택 영역 확대/축소 (PD-448): the zoom at which the selected cells just fill the window, as the spreadsheet program's
  // command does, kept to the range a sheet may take (10 to 400 percent, `zoom-range.js`). The size of the selection is
  // read from the grid (`colLeft`, `rowTop`, which count hidden rows and columns as zero), the size of the window from the
  // viewport as it is on the screen, so the answer does not depend on the zoom the window has now.

  const SCROLLBAR_PX = 16; // the bar of the viewport takes room the cells cannot use

  // The percent at which a selection `selW` by `selH` px (at 100 percent) plus the headings `headW` by `headH` fits in a
  // viewport `viewW` by `viewH` screen px; the smaller of the two fits, rounded down, within `min` and `max`.
  function fitPercent({ selW, selH, headW, headH, viewW, viewH, min, max }) {
    const needW = selW + headW;
    const needH = selH + headH;
    if (!(needW > 0) || !(needH > 0) || !(viewW > 0) || !(viewH > 0)) return null;
    const percent = Math.floor(Math.min((100 * viewW) / needW, (100 * viewH) / needH));
    return Math.max(min, Math.min(max, percent));
  }

  function createSheetZoomSelection({ document, grid, getRange }) {
    const range = host.__EASYOFFICE_ZOOM_RANGE__.rangeOf("SHEET");

    function say(text) {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = text;
    }

    function run() {
      const vp = document.getElementById("sheet-viewport");
      const zoomApi = host.__EASYOFFICE_ZOOM__;
      if (!vp || !zoomApi) return Promise.resolve(false);
      const rg = getRange();
      const box = zoomApi.screenRect ? zoomApi.screenRect(vp) : vp.getBoundingClientRect();
      const percent = fitPercent({
        selW: grid.colLeft(rg.c2 + 1) - grid.colLeft(rg.c1),
        selH: grid.rowTop(rg.r2 + 1) - grid.rowTop(rg.r1),
        headW: grid.ROW_HEAD_W,
        headH: grid.HEAD_H,
        viewW: box.width - SCROLLBAR_PX,
        viewH: box.height - SCROLLBAR_PX,
        min: range.min,
        max: range.max,
      });
      if (percent === null) return Promise.resolve(false);
      zoomApi.apply(percent);
      // The selection starts at the top left of the window.
      vp.scrollLeft = grid.colLeft(rg.c1);
      vp.scrollTop = grid.rowTop(rg.r1);
      grid.renderWindow(false);
      say("확대/축소: " + percent + "%");
      return Promise.resolve(true);
    }

    return { actions: { "zoom-selection": run } };
  }

  host.__EASYOFFICE_SHEET_ZOOM_SELECTION_FIT__ = fitPercent;
  host.__EASYOFFICE_CREATE_SHEET_ZOOM_SELECTION__ = createSheetZoomSelection;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
