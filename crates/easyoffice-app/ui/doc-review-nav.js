(function (host) {
  "use strict";

  // 검토 ▸ 변경 내용: which tracked change the caret or the selection is on, and the one before and after it (`doc-notes-ui.js`
  // accepts, rejects and moves with these). A change is every `ins` and `del` of one revision id (`doc-notes.js`). The order of
  // the document is the order of `querySelectorAll`; where the caret is against an element is compared by the child
  // indexes on the way to each (no range method that a window lacks is needed).

  const REVISION_SELECTOR = "ins[data-eo-rev-id], del[data-eo-rev-id]";

  const indexIn = (node) => Array.prototype.indexOf.call(node.parentNode.childNodes, node);

  // The child indexes from the root of the point (`node`, `offset`): a text node's offset is its last index.
  function pathOf(node, offset = null) {
    const path = [];
    for (let cur = node; cur?.parentNode; cur = cur.parentNode) path.unshift(indexIn(cur));
    return offset === null ? path : [...path, offset];
  }

  function comparePaths(a, b) {
    for (let i = 0; i < Math.min(a.length, b.length); i += 1) {
      if (a[i] !== b[i]) return a[i] - b[i];
    }
    return a.length - b.length;
  }

  const revisionElements = (root) => Array.from(root.querySelectorAll(REVISION_SELECTOR));

  const touches = (range, el) =>
    range.collapsed || typeof range.intersectsNode !== "function"
      ? el.contains(range.startContainer) || el.contains(range.endContainer)
      : range.intersectsNode(el);

  // The ids of the changes the selection touches, or the one the caret is in, in document order.
  function idsAt(root, range) {
    if (!range || !root.contains(range.startContainer)) return [];
    const ids = [];
    for (const el of revisionElements(root)) {
      if (touches(range, el) && !ids.includes(el.dataset.eoRevId)) ids.push(el.dataset.eoRevId);
    }
    return ids;
  }

  // The first element of the next (`dir` 1) or the previous (`dir` -1) change from the point where the range starts, or null.
  // A caret inside a change goes on from that change, whatever the length of its pieces.
  function adjacent(root, range, dir) {
    if (!range || !root.contains(range.startContainer)) return null;
    const all = revisionElements(root);
    const current = all.find((el) => el.contains(range.startContainer));
    const point = pathOf(range.startContainer, range.startOffset);
    const paths = new Map(all.map((el) => [el, pathOf(el)]));
    // A caret at (parent, i) is just before the child i: when that child is a change, it is the next one (equal paths).
    const after = (el) => (current ? comparePaths(paths.get(el), paths.get(current)) > 0 && el.dataset.eoRevId !== current.dataset.eoRevId : comparePaths(paths.get(el), point) >= 0);
    const before = (el) => (current ? comparePaths(paths.get(el), paths.get(current)) < 0 && el.dataset.eoRevId !== current.dataset.eoRevId : comparePaths(paths.get(el), point) < 0);
    const target = dir > 0 ? all.find(after) : all.findLast(before);
    return target ? all.find((el) => el.dataset.eoRevId === target.dataset.eoRevId) : null;
  }

  host.__EASYOFFICE_DOC_REVIEW_NAV__ = { idsAt, adjacent };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
