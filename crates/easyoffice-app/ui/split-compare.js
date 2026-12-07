(function (host) {
  "use strict";

  function buildSplitCompareBody(document, mod, ctx) {
    const body = document.createElement("div");
    body.className = "split-compare-body";
    if (mod === "DOC" || mod === "HWP") {
      const editor = document.getElementById("doc-editor");
      for (const el of Array.from(editor?.children || [])) {
        if (ctx.isNonParagraphStudioContainer(el)) continue;
        const tag = String(el.tagName || "").toUpperCase();
        if (tag === "TABLE") {
          const tbl = document.createElement("table");
          tbl.className = "split-compare-table";
          for (const srcTr of Array.from(el.querySelectorAll("tr")).slice(0, 20)) {
            const tr = document.createElement("tr");
            for (const srcCell of Array.from(srcTr.children).slice(0, 8)) {
              const td = document.createElement("td");
              td.textContent = (srcCell.textContent || "").trim();
              tr.appendChild(td);
            }
            tbl.appendChild(tr);
          }
          body.appendChild(tbl);
          continue;
        }
        const txt = (el.textContent || "").trim();
        if (!txt) continue;
        const p = document.createElement(/^H[1-6]$/.test(tag) ? tag.toLowerCase() : "p");
        p.textContent = txt;
        body.appendChild(p);
      }
      return body;
    }
    if (mod === "SHEET") {
      const sName = ctx.getActiveSheetName();
      const map = ctx.sheetDataStore[sName] || {};
      const tbl = document.createElement("table");
      tbl.className = "split-compare-table";
      const utils = host.__EASYOFFICE_SHEET_UTILS__;
      let maxR = 1, maxC = 1;
      for (const ref of Object.keys(map)) {
        const at = ctx.parseCellRefParts?.(ref) || host.__EASYOFFICE_SHEET_GRID_UTILS__?.parseRef?.(ref);
        if (at) { maxR = Math.min(25, Math.max(maxR, at.row)); maxC = Math.min(8, Math.max(maxC, at.col)); }
      }
      for (let r = 1; r <= maxR; r += 1) {
        const tr = document.createElement("tr");
        for (let c = 1; c <= maxC; c += 1) {
          const td = document.createElement("td");
          const col = utils?.colIndexToLetters ? utils.colIndexToLetters(c - 1) : String.fromCharCode(64 + c);
          const ent = map[col + r];
          td.textContent = ent ? String(ent.value ?? ent.formula ?? "") : "";
          tr.appendChild(td);
        }
        tbl.appendChild(tr);
      }
      body.appendChild(tbl);
      return body;
    }
    if (mod === "SLIDE") {
      ctx.slideDeckState.forEach((s, idx) => {
        const card = document.createElement("div");
        const h = document.createElement("div");
        h.className = "split-compare-heading";
        h.textContent = (idx + 1) + ". " + (s.title || "제목 없음");
        card.appendChild(h);
        const sub = [s.lower, s.notes].filter(Boolean).join(" · ");
        if (sub) {
          const p = document.createElement("p");
          p.textContent = sub;
          card.appendChild(p);
        }
        body.appendChild(card);
      });
      return body;
    }
    const text = String(ctx.extractEditableDocumentText() || "");
    for (const line of text.split("\n").slice(0, 60)) {
      if (!line.trim()) continue;
      const p = document.createElement("p");
      p.textContent = line;
      body.appendChild(p);
    }
    return body;
  }

  function syncSplitComparePane(document, stage, ctx) {
    if (!stage) return;
    const existing = stage.querySelector(".split-compare-pane");
    if (stage.dataset.splitView !== "true") {
      if (existing) existing.remove();
      return;
    }
    const mod = ctx.getActiveModule();
    const pane = existing || document.createElement("aside");
    pane.className = "split-compare-pane";
    pane.dataset.splitCompare = "true";
    const heading = document.createElement("div");
    heading.className = "split-compare-heading";
    const docName = ctx.getWindowBridge?.()?.getDocumentName(mod) || "";
    heading.textContent = mod === "SHEET" ? ctx.getActiveSheetName() : (docName || document.querySelector("#doc-editor h1")?.textContent?.trim() || "분할 보기");
    pane.replaceChildren(heading, buildSplitCompareBody(document, mod, ctx));
    if (!existing) stage.appendChild(pane);
  }

  host.__EASYOFFICE_SPLIT_COMPARE__ = { syncSplitComparePane };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
