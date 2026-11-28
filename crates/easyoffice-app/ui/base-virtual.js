// Cleanroom virtual row layout and visible-window range calculator for datasheet scrolling (PD-290, PD-294).
// Stores prefix-summed item offsets and heights in a flat Float64Array `[start, size]` layout buffer
// to avoid per-row allocations and isolate DOM rendering (`base-grid-window.js`) from viewport arithmetic.

(function (host) {
  "use strict";

  const STRIDE = 2;
  const START_SLOT = 0;
  const SIZE_SLOT = 1;

  function findNearestBinarySearch(low, high, getCurrentValue, value) {
    let lo = low;
    let hi = high;
    while (lo <= hi) {
      const mid = (lo + hi) >>> 1;
      const candidate = getCurrentValue(mid);
      if (candidate === value) return mid;
      if (candidate < value) lo = mid + 1;
      else hi = mid - 1;
    }
    return lo > 0 ? lo - 1 : 0;
  }

  function findNearestBinarySearchFlat(flat, high, value) {
    let lo = 0;
    let hi = high;
    while (lo <= hi) {
      const mid = (lo + hi) >>> 1;
      const start = flat[mid * STRIDE + START_SLOT];
      if (start === value) return mid;
      if (start < value) lo = mid + 1;
      else hi = mid - 1;
    }
    return lo > 0 ? lo - 1 : 0;
  }

  function layoutItems(count, sizeAt, scrollMargin, previous) {
    const needed = count * STRIDE;
    const buffer = previous && previous.length >= needed ? previous : new Float64Array(needed);
    let cursor = scrollMargin;
    for (let i = 0; i < count; i += 1) {
      const itemSize = sizeAt(i);
      const base = i * STRIDE;
      buffer[base + START_SLOT] = cursor;
      buffer[base + SIZE_SLOT] = itemSize;
      cursor += itemSize;
    }
    return buffer;
  }

  function listEnd(flat, count) {
    if (count === 0) return 0;
    const last = (count - 1) * STRIDE;
    return flat[last + START_SLOT] + flat[last + SIZE_SLOT];
  }

  function calculateRange(flat, count, outerSize, scrollOffset, trailing) {
    if (count === 0 || outerSize === 0) return null;
    if (count <= 1) return { startIndex: 0, endIndex: 0 };
    const lastIdx = count - 1;
    const maxOffset = Math.max(listEnd(flat, count) + trailing - outerSize, 0);
    const clampedOffset = Math.min(scrollOffset, maxOffset);
    const startIndex = findNearestBinarySearchFlat(flat, lastIdx, clampedOffset);
    const viewportEnd = clampedOffset + outerSize;
    let endIndex = startIndex;
    while (
      endIndex < lastIdx &&
      flat[endIndex * STRIDE + START_SLOT] + flat[endIndex * STRIDE + SIZE_SLOT] < viewportEnd
    ) {
      endIndex += 1;
    }
    return { startIndex, endIndex };
  }

  function extendRange(range, overscan, count) {
    return {
      from: Math.max(0, range.startIndex - overscan),
      to: Math.min(count - 1, range.endIndex + overscan),
    };
  }

  function offsetForIndex(flat, count, index, align, view) {
    if (count === 0) return null;
    const idx = Math.max(0, Math.min(index, count - 1));
    const base = idx * STRIDE;
    const itemStart = flat[base + START_SLOT];
    const itemEnd = itemStart + flat[base + SIZE_SLOT];
    const innerSpan = Math.max(view.size - view.padStart - view.padEnd, 0);

    let mode = align;
    if (mode === "auto") {
      const visibleTop = view.offset + view.padStart;
      const visibleBottom = view.offset + view.size - view.padEnd;
      if (innerSpan > 0 && itemEnd - itemStart > innerSpan) {
        if (itemStart <= visibleTop && itemEnd >= visibleBottom) return view.offset;
        mode = "start";
      } else if (itemEnd >= visibleBottom) {
        mode = "end";
      } else if (itemStart <= visibleTop) {
        mode = "start";
      } else {
        return view.offset;
      }
    }

    if (mode === "end" && idx === count - 1) return Math.max(view.max, 0);
    const desired = mode === "end" ? itemEnd + view.padEnd - view.size : itemStart - view.padStart;
    return Math.max(0, Math.min(view.max, desired));
  }

  host.__EASYOFFICE_BASE_VIRTUAL__ = Object.freeze({
    findNearestBinarySearch,
    findNearestBinarySearchFlat,
    layoutItems,
    listEnd,
    calculateRange,
    extendRange,
    offsetForIndex,
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
