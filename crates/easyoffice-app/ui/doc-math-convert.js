(function (host) {
  "use strict";

  // Clean-room W3C MathML Core <-> OOXML OMML (`ECMA-376-1` §22.1) <-> LaTeX converter (`PD-405` / `PD-415`):
  // maps MathML structure elements to `m:f`/`m:rad`/`m:sSup`/`m:sSub`/`m:sSubSup`/`m:d`/`m:nary`/`m:m`/`m:acc`/`m:limLow`/`m:limUpp`
  // and back under strict limits (`MAX_OMML_CHARS = 32768`, `MAX_NODES = 2000`, `MAX_DEPTH = 24`).

  const MAX_OMML_CHARS = 32768;
  const MAX_NODES = 2000;
  const MAX_DEPTH = 24;
  const MAX_INPUT_CHARS = 262144;
  const ENTITIES = { "&amp;": "&", "&lt;": "<", "&gt;": ">", "&quot;": "\"", "&apos;": "'" };
  const TOKENS = new Set(["mi", "mn", "mo", "mtext", "ms"]);
  // The invisible operators the field library puts between a function and its argument, and between factors.
  const INVISIBLE = /^[⁡⁢⁣⁤]$/;
  // The signs a big operator's operand stops at (Word's: the sum and the difference of the row, a relation, a comma).
  const ENDS_OPERAND = new Set(["+", "−", "-", "±", "∓", "=", "≠", "<", ">", "≤", "≥", "≈", "≡", ",", ";"]);
  const NARY = new Set(["∑", "∏", "∐", "∫", "∬", "∭", "∮", "∯", "∰", "⋃", "⋂", "⋁", "⋀"]);
  const OPEN = { "(": ")", "[": "]", "{": "}", "|": "|", "⌊": "⌋", "⌈": "⌉", "⟨": "⟩", "‖": "‖" };
  // MathML accent characters and the combining marks OMML keeps them as.
  const ACCENT_OMML = { "^": "̂", "~": "̃", "¯": "̄", "‾": "̄", "˙": "̇", "¨": "̈", [String.fromCharCode(0x2192)]: "⃗" };
  const ACCENT_LATEX = { "̂": "\\hat", "̃": "\\tilde", "̄": "\\bar", "̇": "\\dot", "̈": "\\ddot", "⃗": "\\vec" };
  const NARY_LATEX = { "∑": "\\sum", "∏": "\\prod", "∐": "\\coprod", "∫": "\\int", "∬": "\\iint", "∭": "\\iiint", "∮": "\\oint", "⋃": "\\bigcup", "⋂": "\\bigcap", "⋁": "\\bigvee", "⋀": "\\bigwedge" };
  const FENCE_LATEX = { "(": "(", ")": ")", "[": "[", "]": "]", "{": "\\{", "}": "\\}", "|": "|", "‖": "\\|", "⌊": "\\lfloor", "⌋": "\\rfloor", "⌈": "\\lceil", "⌉": "\\rceil", "⟨": "\\langle", "⟩": "\\rangle", "": "." };
  const FUNCTIONS = new Set(["sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh", "log", "ln", "lg", "exp", "det", "dim", "gcd", "deg", "arg", "lim", "max", "min", "sup", "inf"]);
  const LATEX_SPECIAL = { "\\": "\\backslash ", "{": "\\{", "}": "\\}", "_": "\\_", "^": "\\^{}", "&": "\\&", "#": "\\#", "%": "\\%", "$": "\\$", "~": "\\sim " };

  const unescapeXml = (s) =>
    s.replace(/&(?:amp|lt|gt|quot|apos);/g, (e) => ENTITIES[e]).replace(/&#(x[0-9a-f]+|\d+);/gi, (_, n) => {
      const code = n[0] === "x" || n[0] === "X" ? Number.parseInt(n.slice(1), 16) : Number.parseInt(n, 10);
      return code > 0 && code <= 0x10ffff && !(code >= 0xd800 && code <= 0xdfff) ? String.fromCodePoint(code) : "";
    });
  const escapeXml = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

  // ---- the MathML reader: `{ name, attrs, text, children }`, or null past the bounds or when it is no markup of that form

  const TAG = /<(\/?)([A-Za-z][\w:.-]*)((?:\s+[\w:.-]+\s*=\s*"[^"]*")*)\s*(\/?)>|<!--[\s\S]*?-->|([^<]+)/g;

  function parseMathML(text) {
    if (typeof text !== "string" || text.length > MAX_INPUT_CHARS) return null;
    const root = { name: "", attrs: {}, text: "", children: [] };
    const stack = [root];
    let nodes = 0;
    let consumed = 0;
    for (const m of text.matchAll(TAG)) {
      consumed += m[0].length;
      const top = stack[stack.length - 1];
      if (m[5] !== undefined) top.text += unescapeXml(m[5]);
      else if (m[2] === undefined) continue;
      else if (m[1] === "/") {
        if (stack.length < 2 || top.name !== m[2].replace(/^[\w.-]+:/, "")) return null;
        stack.pop();
      } else {
        nodes += 1;
        if (nodes > MAX_NODES * 2 || stack.length > MAX_DEPTH * 2) return null;
        const attrs = {};
        for (const a of m[3].matchAll(/([\w:.-]+)\s*=\s*"([^"]*)"/g)) attrs[a[1]] = unescapeXml(a[2]);
        const node = { name: m[2].replace(/^[\w.-]+:/, ""), attrs, text: "", children: [] };
        top.children.push(node);
        if (m[4] !== "/") stack.push(node);
      }
    }
    return stack.length === 1 && consumed === text.length && root.children.length > 0 ? root : null;
  }

  // ---- MathML to OMML

  const el = (name, inner = "", val) => `<m:${name}${val === undefined ? "" : ` m:val="${escapeXml(val)}"`}>${inner}</m:${name}>`;
  const run = (text) => el("r", el("t", escapeXml(text)));
  const isNaryOp = (n) => n?.name === "mo" && NARY.has(n.text.trim());
  const visible = (nodes) => nodes.filter((n) => !(n.name === "mspace" || (n.name === "mo" && INVISIBLE.test(n.text.trim()))));

  // The index of the bracket pair a list of nodes is wrapped in (first and last node, the first one's partner closing the last
  // and no deeper pair of the same kind left open or closed early), or null.
  function fence(children) {
    const nodes = visible(children);
    if (nodes.length < 2) return null;
    const first = nodes[0];
    const last = nodes[nodes.length - 1];
    if (first.name !== "mo" || last.name !== "mo") return null;
    const open = first.text.trim();
    const close = last.text.trim();
    if (!(open in OPEN) || OPEN[open] !== close) return null;
    let depth = 0;
    for (const n of nodes.slice(1, -1)) {
      if (n.name !== "mo") continue;
      const t = n.text.trim();
      if (open === close) {
        if (t === open) return null;
      } else if (t === open) depth += 1;
      else if (t === close && (depth -= 1) < 0) return null;
    }
    return depth === 0 ? { open, close, inner: nodes.slice(1, -1) } : null;
  }

  // Per-conversion state marks fallback unwrapping (`changed: true` when unknown or styling containers were flattened).
  function list(nodes, ctx) {
    const items = visible(nodes);
    let out = "";
    let pending = "";
    const flush = () => {
      if (pending) out += run(pending);
      pending = "";
    };
    const operandEnd = (at) => {
      let end = at + 1;
      while (end < items.length && !(items[end].name === "mo" && ENDS_OPERAND.has(items[end].text.trim()))) end += 1;
      return end;
    };
    for (let i = 0; i < items.length; i += 1) {
      const n = items[i];
      if (TOKENS.has(n.name) && !isNaryOp(n)) {
        if (FUNCTIONS.has(n.text.trim())) {
          flush();
          out += run(n.text.trim());
        } else pending += n.text;
        continue;
      }
      flush();
      const base = ["msub", "msup", "msubsup", "munder", "mover", "munderover"].includes(n.name) ? n.children[0] : null;
      if (isNaryOp(n) || isNaryOp(base)) {
        const scripts = isNaryOp(n) ? [] : n.children.slice(1);
        const [sub, sup] = n.name === "msub" || n.name === "munder" ? [scripts[0], null] : n.name === "msup" || n.name === "mover" ? [null, scripts[0]] : [scripts[0], scripts[1]];
        const place = isNaryOp(n) ? "" : n.name.startsWith("munder") || n.name.startsWith("mover") ? "undOvr" : "subSup";
        const end = operandEnd(i);
        out += nary((isNaryOp(n) ? n : base).text.trim(), sub ? list([sub], ctx) : null, sup ? list([sup], ctx) : null, place, list(items.slice(i + 1, end), ctx));
        i = end - 1;
        continue;
      }
      out += structure(n, ctx);
    }
    flush();
    return out;
  }

  function nary(chr, sub, sup, place, operand) {
    const pr = el("chr", "", chr) + (place ? el("limLoc", "", place) : "") + (sub === null ? el("subHide", "", "1") : "") + (sup === null ? el("supHide", "", "1") : "");
    return el("nary", el("naryPr", pr) + el("sub", sub ?? "") + el("sup", sup ?? "") + el("e", operand));
  }

  const arg = (n, ctx) => (n ? list(n.name === "mrow" && !fence(n.children) ? n.children : [n], ctx) : "");

  function structure(n, ctx) {
    const c = n.children;
    switch (n.name) {
      case "mrow": {
        const f = fence(c);
        if (!f) return list(c, ctx);
        const pr = el("dPr", el("begChr", "", f.open) + el("endChr", "", f.close));
        return el("d", pr + el("e", list(f.inner, ctx)));
      }
      case "mfrac": return el("f", el("num", arg(c[0], ctx)) + el("den", arg(c[1], ctx)));
      case "msqrt": return el("rad", el("radPr", el("degHide", "", "1")) + el("deg") + el("e", list(c, ctx)));
      case "mroot": return el("rad", el("deg", arg(c[1], ctx)) + el("e", arg(c[0], ctx)));
      case "msup": return el("sSup", el("e", arg(c[0], ctx)) + el("sup", arg(c[1], ctx)));
      case "msub": return el("sSub", el("e", arg(c[0], ctx)) + el("sub", arg(c[1], ctx)));
      case "msubsup": return el("sSubSup", el("e", arg(c[0], ctx)) + el("sub", arg(c[1], ctx)) + el("sup", arg(c[2], ctx)));
      case "munder": return el("limLow", el("e", arg(c[0], ctx)) + el("lim", arg(c[1], ctx)));
      case "munderover": return el("limUpp", el("e", el("limLow", el("e", arg(c[0], ctx)) + el("lim", arg(c[1], ctx)))) + el("lim", arg(c[2], ctx)));
      case "mover": {
        const mark = c[1]?.name === "mo" ? c[1].text.trim() : "";
        if (n.attrs.accent === "true" && mark) return el("acc", el("accPr", el("chr", "", ACCENT_OMML[mark] ?? mark)) + el("e", arg(c[0], ctx)));
        return el("limUpp", el("e", arg(c[0], ctx)) + el("lim", arg(c[1], ctx)));
      }
      case "mtable":
        return el("m", c.filter((r) => r.name === "mtr").map((r) => el("mr", r.children.filter((d) => d.name === "mtd").map((d) => el("e", list(d.children, ctx))).join(""))).join(""));
      case "semantics": return c[0] ? structure(c[0], ctx) : "";
      case "annotation": case "annotation-xml": return "";
      case "mstyle": case "mpadded": case "mphantom": case "menclose": case "math":
        ctx.changed ||= n.name === "mphantom" || n.name === "menclose";
        return list(c, ctx);
      default:
        ctx.changed = true;
        return list(c, ctx);
    }
  }

  // The `m:t` text of an OMML string, in order (the linear text of the equation).
  function linearText(omml) {
    return Array.from(omml.matchAll(/<m:t>([^<]*)<\/m:t>/g), (m) => unescapeXml(m[1])).join("");
  }

  // Whether an OMML string is within the bounds the engine keeps equations to: its size, its number of elements and its depth.
  function withinBounds(omml) {
    if (typeof omml !== "string" || omml.length > MAX_OMML_CHARS) return false;
    let nodes = 0;
    let depth = 0;
    for (const m of omml.matchAll(/<(\/?)m:[A-Za-z]+[^>]*?(\/?)>/g)) {
      if (m[1] === "/") {
        depth -= 1;
        if (depth < 0) return false;
      } else {
        nodes += 1;
        if (nodes > MAX_NODES) return false;
        if (m[2] !== "/") {
          depth += 1;
          if (depth > MAX_DEPTH) return false;
        }
      }
    }
    return depth === 0;
  }

  // `{ omml, text, changed }` for the MathML of an equation (with or without its `math` element), or null when it is no MathML, is
  // empty or is past the bounds. `changed` is true when a part of it was read as its content only.
  function mathmlToOmml(mathml) {
    const tree = parseMathML(mathml);
    if (!tree) return null;
    const ctx = { changed: false };
    const body = list(tree.children, ctx);
    if (!body) return null;
    const omml = el("oMath", body);
    return withinBounds(omml) ? { omml, text: linearText(omml), changed: ctx.changed } : null;
  }

  // ---- OMML to LaTeX

  const kid = (node, name) => node.children.find((c) => c.name === name);
  const valOf = (node, group, key, fallback) => kid(kid(node, group + "Pr") ?? { children: [] }, key)?.val ?? fallback;
  const on = (node, group, key) => {
    const f = kid(kid(node, group + "Pr") ?? { children: [] }, key);
    return Boolean(f) && (f.val === null || !["0", "false", "off"].includes(f.val));
  };

  // The LaTeX of an OMML equation, or null when it has an element that has no LaTeX here (the equation is then not edited).
  function ommlToLatex(omml) {
    const parse = host.__EASYOFFICE_DOC_WORD_MATH__?.parseOmml;
    const tree = parse ? parse(omml) : null;
    const top = tree?.children[0];
    if (!top || tree.children.length !== 1) return null;
    let failed = false;
    const text = (t) => {
      const plain = t.trim();
      if (FUNCTIONS.has(plain)) return `\\${plain} `;
      return Array.from(t, (ch) => (/\s/u.test(ch) ? "\\ " : LATEX_SPECIAL[ch] ?? ch)).join("");
    };
    const body = (node) => (node ? seq(node.children) : "");
    const group = (node) => `{${body(node)}}`;
    function seq(nodes) {
      let out = "";
      for (const c of nodes) out += one(c);
      return out;
    }
    function one(c) {
      switch (c.name) {
        case "r": return c.children.filter((x) => x.name === "t").map((x) => text(x.text)).join("");
        case "f": return `\\frac${group(kid(c, "num"))}${group(kid(c, "den"))}`;
        case "rad": return on(c, "rad", "degHide") || !kid(c, "deg")?.children.length ? `\\sqrt${group(kid(c, "e"))}` : `\\sqrt[${body(kid(c, "deg"))}]${group(kid(c, "e"))}`;
        case "sSup": return `${group(kid(c, "e"))}^${group(kid(c, "sup"))}`;
        case "sSub": return `${group(kid(c, "e"))}_${group(kid(c, "sub"))}`;
        case "sSubSup": return `${group(kid(c, "e"))}_${group(kid(c, "sub"))}^${group(kid(c, "sup"))}`;
        case "sPre": return `{}_${group(kid(c, "sub"))}^${group(kid(c, "sup"))}${group(kid(c, "e"))}`;
        case "d": {
          const begin = valOf(c, "d", "begChr", "(");
          const end = valOf(c, "d", "endChr", ")");
          const sep = valOf(c, "d", "sepChr", "|");
          const parts = c.children.filter((x) => x.name === "e").map(body);
          return `\\left${FENCE_LATEX[begin] ?? begin}${parts.join(sep === "|" ? "\\mid " : text(sep))}\\right${FENCE_LATEX[end] ?? end}`;
        }
        case "nary": {
          const chr = valOf(c, "nary", "chr", "∫");
          const sub = kid(c, "sub") && !on(c, "nary", "subHide") ? `_${group(kid(c, "sub"))}` : "";
          const sup = kid(c, "sup") && !on(c, "nary", "supHide") ? `^${group(kid(c, "sup"))}` : "";
          return `${NARY_LATEX[chr] ?? chr}${sub}${sup}${group(kid(c, "e"))}`;
        }
        case "func": return `${body(kid(c, "fName"))}${group(kid(c, "e"))}`;
        case "limLow": {
          const base = kid(c, "e");
          const name = base?.children.length === 1 && base.children[0].name === "r" ? one(base.children[0]).trim() : "";
          return /^\\(lim|max|min|sup|inf)$/.test(name) ? `${name}_${group(kid(c, "lim"))}` : `\\underset${group(kid(c, "lim"))}${group(base)}`;
        }
        case "limUpp": return `\\overset${group(kid(c, "lim"))}${group(kid(c, "e"))}`;
        case "acc": {
          const mark = valOf(c, "acc", "chr", "̂");
          return ACCENT_LATEX[mark] ? `${ACCENT_LATEX[mark]}${group(kid(c, "e"))}` : ((failed = true), "");
        }
        case "bar": return `${valOf(c, "bar", "pos", "bot") === "top" ? "\\overline" : "\\underline"}${group(kid(c, "e"))}`;
        case "m": return `\\begin{matrix}${c.children.filter((r) => r.name === "mr").map((r) => r.children.filter((x) => x.name === "e").map(body).join(" & ")).join(" \\\\ ")}\\end{matrix}`;
        case "e": case "num": case "den": case "fName": case "box": return body(c);
        case "oMathPara": case "oMath": return body(c);
        default: failed = true; return "";
      }
    }
    const latex = seq(top.name === "oMathPara" ? top.children.filter((x) => x.name === "oMath").flatMap((x) => x.children) : top.children);
    return failed ? null : latex;
  }

  host.__EASYOFFICE_DOC_MATH_CONVERT__ = { parseMathML, mathmlToOmml, ommlToLatex, linearText, withinBounds, MAX_OMML_CHARS };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
