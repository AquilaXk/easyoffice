// W3C CSS Box Model cell editor overlay sizing and DOM Selection/Range caret helpers.
// Expands unwrapped cells rightward within available viewport width before wrapping vertically;
// keeps wrapped cell widths anchored and stretches vertical CSS custom properties (`--ew`, `--eh`, `--ch`).
(function (host) {
  "use strict";

  // The boxes of the grid are read in screen px and the cell grows in the px of the zoomed grid (PD-456).
  const layoutPx = (px) => host.__EASYOFFICE_ZOOM__?.toLayout(px) ?? px;
  const screenRect = (el) => host.__EASYOFFICE_ZOOM__?.screenRect(el) ?? el.getBoundingClientRect();
  const GAP = 5;
  const BORDER = 2;

  function fitEditBox({ cellW, cellH, naturalW, availW, wrap, heightAt }) {
    if (wrap) {
      const wrappedH = Math.ceil(heightAt(cellW));
      return wrappedH > cellH ? { grow: true, wrap: true, w: cellW, h: wrappedH } : { grow: false, wrap: false, w: cellW, h: cellH };
    }
    const targetW = Math.ceil(naturalW) + GAP;
    if (targetW <= cellW) return { grow: false, wrap: false, w: cellW, h: cellH };
    const limitW = Math.max(cellW, availW - BORDER * 2);
    if (targetW <= limitW) return { grow: true, wrap: false, w: targetW, h: cellH };
    return {
      grow: true,
      wrap: true,
      w: limitW,
      h: Math.max(cellH, Math.ceil(heightAt(limitW))),
    };
  }

  const isFiniteNum = (n) => typeof n === "number" && Number.isFinite(n);

  function createEditBox({ document, isFixedRow, rowHeightOf }) {
    const viewport = () => document.getElementById("sheet-viewport");

    function release(td) {
      if (!td.classList.contains("edit-grow")) return;
      td.classList.remove("edit-grow", "edit-wrap");
      td.style.removeProperty("--ew");
      td.style.removeProperty("--eh");
      td.style.removeProperty("--ch");
    }

    function computeAvailableWidth(td) {
      const vp = viewport();
      if (!vp || typeof vp.getBoundingClientRect !== "function") return NaN;
      const scrollbarW = (vp.offsetWidth || 0) - (vp.clientWidth || 0);
      return layoutPx(screenRect(vp).right - screenRect(td).left) - scrollbarW;
    }

    function probeHeight(td, w, wrap) {
      td.classList.add("edit-grow");
      td.classList.toggle("edit-wrap", wrap);
      td.style.setProperty("--ew", w + "px");
      td.style.removeProperty("--eh");
      return td.offsetHeight;
    }

    function fit(td) {
      if (td.classList.contains("merge-anchor")) return;
      release(td);
      const wrap = Boolean(td._st?.wrap);
      if (wrap && !isFixedRow(td)) return;
      const cellW = td.offsetWidth;
      const modelH = typeof rowHeightOf === "function" ? rowHeightOf(td) : NaN;
      const cellH = isFiniteNum(modelH) && modelH > 0 ? modelH : td.offsetHeight;
      if (!isFiniteNum(cellW) || !isFiniteNum(cellH) || cellW <= 0) return;

      let naturalW = 0;
      if (!wrap) {
        td.classList.add("edit-measure");
        naturalW = td.offsetWidth;
        td.classList.remove("edit-measure");
        if (!isFiniteNum(naturalW)) return;
      }

      const availW = computeAvailableWidth(td);
      const box = fitEditBox({
        cellW,
        cellH,
        naturalW,
        availW: isFiniteNum(availW) ? availW : cellW,
        wrap,
        heightAt: (w) => probeHeight(td, w, true),
      });
      if (!box.wrap) {
        const minH = Math.ceil(probeHeight(td, box.w, false));
        if (isFiniteNum(minH) && minH > cellH) {
          box.grow = true;
          box.h = Math.max(box.h, minH);
        }
      }
      release(td);
      if (!box.grow) return;
      td.classList.add("edit-grow");
      td.classList.toggle("edit-wrap", box.wrap);
      td.style.setProperty("--ew", box.w + "px");
      td.style.setProperty("--eh", box.h + "px");
      td.style.setProperty("--ch", cellH + "px");
    }

    return { fit, release };
  }

  function setCaretRange(document, hostEnv, td, from, to = from) {
    const selObj = typeof hostEnv.getSelection === "function" ? hostEnv.getSelection() : null;
    if (!selObj || typeof document.createRange !== "function") return;
    const range = document.createRange();
    const first = td.firstChild;
    if (first && first.nodeType === 3) {
      const len = (first.textContent || "").length;
      const startOff = Math.max(0, Math.min(from, len));
      const endOff = Math.max(startOff, Math.min(to, len));
      range.setStart(first, startOff);
      range.setEnd(first, endOff);
    } else if (typeof range.selectNodeContents === "function") {
      range.selectNodeContents(td);
      range.collapse?.(false);
    } else {
      const count = (td.childNodes || []).length;
      range.setStart(td, count);
      range.setEnd(td, count);
    }
    selObj.removeAllRanges?.();
    selObj.addRange?.(range);
  }

  function placeCaret(document, hostEnv, td) {
    const selObj = typeof hostEnv.getSelection === "function" ? hostEnv.getSelection() : null;
    if (!selObj || typeof document.createRange !== "function") return;
    const range = document.createRange();
    if (typeof range.selectNodeContents === "function") {
      range.selectNodeContents(td);
      range.collapse?.(false);
      selObj.removeAllRanges?.();
      selObj.addRange?.(range);
    } else {
      setCaretRange(document, hostEnv, td, (td.textContent || "").length);
    }
  }

  // Iterative preorder DOM traversal avoiding call-stack depth overflow on nested markup.
  function textOffsetIn(root, target, offset) {
    if (target === root) {
      let acc = 0;
      const children = root.childNodes || [];
      const limit = Math.min(offset, children.length);
      for (let i = 0; i < limit; i += 1) acc += (children[i].textContent || "").length;
      return acc;
    }
    let acc = 0;
    const rootChildren = root.childNodes || [];
    const stack = [];
    for (let i = rootChildren.length - 1; i >= 0; i -= 1) stack.push(rootChildren[i]);
    while (stack.length > 0) {
      const node = stack.pop();
      if (node === target) {
        if (node.nodeType === 3) {
          return acc + Math.max(0, Math.min(offset, (node.textContent || "").length));
        }
        const kids = node.childNodes || [];
        const limit = Math.min(offset, kids.length);
        for (let i = 0; i < limit; i += 1) acc += (kids[i].textContent || "").length;
        return acc;
      }
      if (node.nodeType === 3) {
        acc += (node.textContent || "").length;
      } else {
        const kids = node.childNodes || [];
        for (let i = kids.length - 1; i >= 0; i -= 1) stack.push(kids[i]);
      }
    }
    return null;
  }

  function spliceTextAt(raw, start, end, ch) {
    const s = String(raw || "");
    const a = Math.max(0, Math.min(start ?? s.length, s.length));
    const b = Math.max(a, Math.min(end ?? a, s.length));
    return { text: s.slice(0, a) + ch + s.slice(b), caret: a + ch.length };
  }

  host.__EASYOFFICE_SHEET_EDIT_BOX__ = { GAP, BORDER, fitEditBox, createEditBox, setCaretRange, placeCaret, textOffsetIn, spliceTextAt };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
