(function (host) {
  "use strict";

  // Clean-room OMML -> W3C MathML Core renderer (`ECMA-376-1` §22.1, `W3C MathML Core`, `PD-401` / `PD-415`):
  // maps sanitized OMML (`span.eo-math[data-eo-omml]`) to standard MathML elements (`mrow`, `mi`/`mn`/`mo`,
  // `mfrac`, `msqrt`/`mroot`, `msup`/`msub`/`msubsup`, `munder`/`mover`/`munderover`, `mtable`/`mtr`/`mtd`)
  // under strict tree bounds (`MAX_DEPTH = 24`, `MAX_NODES = 2000`, `MAX_OMML_CHARS = 32768`).

  const MML = "http://www.w3.org/1998/Math/MathML";
  const MAX_DEPTH = 24;
  const MAX_NODES = 2000;
  // The engine's bound on one equation, in bytes of its OMML (an equation in characters is never longer than in bytes).
  const MAX_OMML_CHARS = 32768;
  const TOKEN = /<(\/?)m:([A-Za-z]+)(?:\s+m:val="([^"]*)")?\s*(\/?)>|([^<]+)/g;
  const ENTITIES = { amp: "&", lt: "<", gt: ">", quot: "\"", apos: "'" };
  function unescapeXml(s) {
    if (!s.includes("&")) return s;
    return s.replace(/&(?:(amp|lt|gt|quot|apos)|#([0-9]{1,7})|#x([0-9a-fA-F]{1,6}));/g, (full, named, dec, hex) => {
      if (named) return ENTITIES[named];
      const cp = dec ? parseInt(dec, 10) : parseInt(hex, 16);
      return cp >= 1 && cp <= 0x10ffff && (cp < 0xd800 || cp > 0xdfff) ? String.fromCodePoint(cp) : full;
    });
  }

  // The elements of an OMML string in the engine's form: `{ name, val, text, children }`, or null when it is not that form.
  function parseOmml(omml) {
    const root = { name: "", val: null, text: "", children: [] };
    const stack = [root];
    let nodes = 0;
    let consumed = 0;
    for (const m of omml.matchAll(TOKEN)) {
      consumed += m[0].length;
      const top = stack[stack.length - 1];
      if (m[5] !== undefined) {
        top.text += unescapeXml(m[5]);
      } else if (m[1] === "/") {
        if (m[3] !== undefined || m[4] === "/" || stack.length < 2 || top.name !== m[2]) return null;
        stack.pop();
      } else {
        nodes += 1;
        if (nodes > MAX_NODES || stack.length > MAX_DEPTH + 1) return null;
        const node = { name: m[2], val: m[3] === undefined ? null : unescapeXml(m[3]), text: "", children: [] };
        top.children.push(node);
        if (m[4] !== "/") stack.push(node);
      }
    }
    return stack.length === 1 && consumed === omml.length ? root : null;
  }

  const make = (doc, name, children, attrs) => {
    const el = doc.createElementNS(MML, name);
    for (const [k, v] of Object.entries(attrs ?? {})) el.setAttribute(k, v);
    for (const child of children ?? []) if (child) el.appendChild(child);
    return el;
  };

  // A run's text: digits are numbers, letters identifiers, anything else an operator.
  function tokens(doc, text) {
    const out = [];
    for (const piece of text.match(/\d+(?:\.\d+)?|\p{L}+|\s+|./gu) ?? []) {
      if (/^\s+$/.test(piece)) continue;
      out.push(make(doc, /^\d/.test(piece) ? "mn" : /^\p{L}/u.test(piece) ? "mi" : "mo", [doc.createTextNode(piece)]));
    }
    return out;
  }

  const child = (el, name) => el.children.find((c) => c.name === name);
  function propOf(el, name, key) {
    const pr = child(el, name + "Pr");
    return pr ? child(pr, key) ?? null : null;
  }
  // A property element of the `...Pr` of `el` that is on (`m:val` absent, or not 0, false or off).
  function flag(el, name, key) {
    const f = propOf(el, name, key);
    return f !== null && (f.val === null || !["0", "false", "off"].includes(f.val));
  }
  const charOf = (el, name, key, fallback) => propOf(el, name, key)?.val ?? fallback;

  // The MathML children of an OMML element.
  function render(doc, el) {
    const row = (e) => make(doc, "mrow", e ? render(doc, e) : []);
    const arg = (e, name) => row(child(e, name));
    const mo = (text) => make(doc, "mo", [doc.createTextNode(text)]);
    const out = [];
    for (const c of el.children) {
      switch (c.name) {
        case "r":
          for (const t of c.children) {
            if (t.name === "t") out.push(...tokens(doc, t.text));
          }
          break;
        case "f": out.push(make(doc, "mfrac", [arg(c, "num"), arg(c, "den")])); break;
        case "rad": out.push(flag(c, "rad", "degHide") ? make(doc, "msqrt", [arg(c, "e")]) : make(doc, "mroot", [arg(c, "e"), arg(c, "deg")])); break;
        case "sSup": out.push(make(doc, "msup", [arg(c, "e"), arg(c, "sup")])); break;
        case "sSub": out.push(make(doc, "msub", [arg(c, "e"), arg(c, "sub")])); break;
        case "sSubSup": out.push(make(doc, "msubsup", [arg(c, "e"), arg(c, "sub"), arg(c, "sup")])); break;
        case "sPre": out.push(make(doc, "mrow", [make(doc, "msubsup", [make(doc, "mo"), arg(c, "sub"), arg(c, "sup")]), arg(c, "e")])); break;
        case "d": {
          const items = [mo(charOf(c, "d", "begChr", "("))];
          for (const x of c.children) {
            if (x.name === "e") items.push(row(x));
          }
          items.push(mo(charOf(c, "d", "endChr", ")")));
          out.push(make(doc, "mrow", items));
          break;
        }
        case "nary": {
          const op = mo(charOf(c, "nary", "chr", "∫"));
          const sub = child(c, "sub") && !flag(c, "nary", "subHide") ? arg(c, "sub") : null;
          const sup = child(c, "sup") && !flag(c, "nary", "supHide") ? arg(c, "sup") : null;
          const head = sub && sup ? make(doc, "munderover", [op, sub, sup]) : sup ? make(doc, "mover", [op, sup]) : sub ? make(doc, "munder", [op, sub]) : op;
          out.push(make(doc, "mrow", [head, arg(c, "e")]));
          break;
        }
        case "func": out.push(make(doc, "mrow", [arg(c, "fName"), arg(c, "e")])); break;
        case "limLow": out.push(make(doc, "munder", [arg(c, "e"), arg(c, "lim")])); break;
        case "limUpp": out.push(make(doc, "mover", [arg(c, "e"), arg(c, "lim")])); break;
        case "acc": out.push(make(doc, "mover", [arg(c, "e"), mo(charOf(c, "acc", "chr", "̂"))], { accent: "true" })); break;
        case "groupChr": {
          const above = charOf(c, "groupChr", "pos", "bot") === "top";
          out.push(make(doc, above ? "mover" : "munder", [arg(c, "e"), mo(charOf(c, "groupChr", "chr", "⏟"))]));
          break;
        }
        case "bar": out.push(make(doc, "mrow", render(doc, c), { style: "text-decoration: " + (charOf(c, "bar", "pos", "bot") === "top" ? "overline" : "underline") })); break;
        case "eqArr": {
          const rows = [];
          for (const x of c.children) {
            if (x.name === "e") rows.push(make(doc, "mtr", [make(doc, "mtd", [row(x)])]));
          }
          out.push(make(doc, "mtable", rows));
          break;
        }
        case "m": {
          const rows = [];
          for (const mr of c.children) {
            if (mr.name !== "mr") continue;
            const cells = [];
            for (const x of mr.children) {
              if (x.name === "e") cells.push(make(doc, "mtd", [row(x)]));
            }
            rows.push(make(doc, "mtr", cells));
          }
          out.push(make(doc, "mtable", rows));
          break;
        }
        case "e": case "num": case "den": case "box": case "borderBox": case "phant": case "oMath": out.push(row(c)); break;
        default: break;
      }
    }
    return out;
  }

  // The MathML `math` element of an OMML string, or null when it is not an equation in the engine's form.
  function toMathML(doc, omml) {
    if (typeof omml !== "string" || omml.length > MAX_OMML_CHARS || !omml.startsWith("<m:oMath")) return null;
    const tree = parseOmml(omml);
    const top = tree?.children[0];
    if (!top || tree.children.length !== 1) return null;
    const display = top.name === "oMathPara";
    const roots = [];
    if (display) {
      for (const c of top.children) if (c.name === "oMath") roots.push(c);
    } else {
      roots.push(top);
    }
    return make(doc, "math", render(doc, { children: roots }), display ? { display: "block" } : {});
  }

  // Draws the equations of `root` that have no MathML yet (the editor's snapshots keep the OMML, not the MathML).
  function hydrate(root) {
    const doc = root.ownerDocument;
    for (const span of root.querySelectorAll?.(".eo-math[data-eo-omml]") ?? []) {
      if (span.firstElementChild?.namespaceURI === MML) continue;
      const math = toMathML(doc, span.dataset.eoOmml);
      span.replaceChildren(...(math ? [math] : [doc.createTextNode(span.dataset.eoMathText ?? "")]));
    }
  }

  function watch(editor) {
    if (!editor || typeof host.MutationObserver !== "function" || editor.dataset.eoMathWatch === "1") return;
    editor.dataset.eoMathWatch = "1";
    let queued = false;
    const observer = new host.MutationObserver(() => {
      if (queued) return;
      queued = true;
      (host.requestAnimationFrame ?? ((fn) => host.setTimeout(fn, 16)))(() => {
        queued = false;
        observer.disconnect();
        hydrate(editor);
        observer.observe(editor, { childList: true, subtree: true });
      });
    });
    observer.observe(editor, { childList: true, subtree: true });
    hydrate(editor);
  }

  host.__EASYOFFICE_DOC_WORD_MATH__ = { toMathML, parseOmml, hydrate, watch, MML };
  const start = () => watch(host.document?.getElementById?.("doc-editor"));
  if (host.document?.readyState === "loading") host.document.addEventListener("DOMContentLoaded", start);
  else start();
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
