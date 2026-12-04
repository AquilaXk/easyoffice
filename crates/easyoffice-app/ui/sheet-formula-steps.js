(function (host) {
  "use strict";

  // 수식 > 수식 분석 > 수식 계산 (PD-454), the model: a formula text is read into a tree (operators, parentheses, function calls),
  // and each step replaces the next part that can be calculated (a cell reference, then an operation or call whose parts are
  // all values) by its value, which the engine calculates (`evaluate`). A range, a name, an array constant and a structured
  // reference stay as written for the call that reads them. Everything is bounded: a longer formula, a deeper nesting, more
  // nodes, more steps or more nested cells than below is refused, so a hostile formula cannot make one click cost more than
  // the limits. The parser is ours (the engine has no step API); the tokens of a reference are those of `sheet-ref-tokens.js`.

  const MAX_FORMULA_CHARS = 8192; // the length the spreadsheet program accepts
  const MAX_TOKENS = 2048;
  const MAX_NODES = 1024;
  const MAX_DEPTH = 64; // the nesting of parentheses, calls and unary signs
  const MAX_STEPS = 256; // the calculations of one evaluation, nested cells included
  const MAX_FRAMES = 8; // the cells stepped into, one inside the other

  const MARK_OPEN = "\u0001";
  const MARK_CLOSE = "\u0002";
  const ERROR_RE = /^#(?:DIV\/0!|N\/A|NAME\?|NULL!|NUM!|REF!|VALUE!|SPILL!|CALC!|GETTING_DATA)$/;
  const NUMBER_RE = /^-?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$/;
  const PREC = { "=": 1, "<>": 1, "<": 1, ">": 1, "<=": 1, ">=": 1, "&": 2, "+": 3, "-": 3, "*": 4, "/": 4, "^": 5 };
  const UNARY_PREC = 7; // a sign binds tighter than `^`, as in the spreadsheet program

  class Unsupported extends Error {}

  // ---- the tokens ---------------------------------------------------------------------------------------------

  const LEXEMES = [
    ["err", /#(?:DIV\/0!|N\/A|NAME\?|NULL!|NUM!|REF!|VALUE!|SPILL!|CALC!)/uy],
    ["num", /(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?/uy],
    ["call", /[\p{L}_\\][\p{L}\p{N}_.]*(?=\()/uy],
    ["name", /[\p{L}_\\][\p{L}\p{N}_.]*/uy],
    ["op", /<>|<=|>=|[-+*/^&=<>%]/uy],
    ["(", /\(/uy],
    [")", /\)/uy],
    [",", /,/uy],
  ];

  // The end of the array constant that starts at `from` (strings inside it may hold braces), or -1.
  function arrayEnd(text, from) {
    let quoted = false;
    for (let at = from + 1; at < text.length; at += 1) {
      if (text[at] === '"') quoted = !quoted;
      else if (!quoted && text[at] === "}") return at + 1;
    }
    return -1;
  }

  function lex(text) {
    const refs = new RegExp(host.__EASYOFFICE_SHEET_REF_TOKENS__.TOKEN_RE.source, "uy");
    const tokens = [];
    let at = 0;
    scan: while (at < text.length) {
      if (/\s/u.test(text[at])) {
        at += 1;
        continue;
      }
      if (tokens.length > MAX_TOKENS) throw new Unsupported("long");
      if (text[at] === "{") {
        const end = arrayEnd(text, at);
        if (end < 0) throw new Unsupported("array");
        tokens.push({ kind: "atom", s: text.slice(at, end) });
        at = end;
        continue;
      }
      refs.lastIndex = at;
      const ref = refs.exec(text);
      if (ref) {
        const s = ref[0];
        const last = tokens[tokens.length - 1];
        if (s.startsWith('"')) tokens.push({ kind: "str", s });
        else if (s.startsWith("[")) {
          // `Table1[Col]` is one name; a lone `[@Col]` is an atom.
          if (last?.kind === "atom" && last.end === at) {
            last.s += s;
            last.end = at + s.length;
          } else tokens.push({ kind: "atom", s, end: at + s.length });
        } else {
          // A range, a column or row range and a reference over several sheets are not one cell.
          const several = ref[2].includes(":") || (ref[1]?.includes(":") && !ref[1].startsWith("'"));
          tokens.push({ kind: "ref", s, range: Boolean(several) });
        }
        at += s.length;
        continue;
      }
      for (const [kind, re] of LEXEMES) {
        re.lastIndex = at;
        const m = re.exec(text);
        if (!m) continue;
        const upper = m[0].toUpperCase();
        if (kind === "name" && (upper === "TRUE" || upper === "FALSE")) tokens.push({ kind: "bool", s: m[0] });
        else if (kind === "name") tokens.push({ kind: "atom", s: m[0], end: at + m[0].length });
        else tokens.push({ kind, s: m[0] });
        at += m[0].length;
        continue scan;
      }
      throw new Unsupported(text[at]); // `:`, `@`, `#`, a stray character
    }
    return tokens;
  }

  // ---- the tree -----------------------------------------------------------------------------------------------

  // `{ root }` of the formula text (without the leading `=`), or `{ error }`: "long", "deep" or "unsupported".
  function parse(text) {
    if (String(text).length > MAX_FORMULA_CHARS) return { error: "long" };
    let tokens;
    try {
      tokens = lex(String(text));
    } catch (err) {
      if (err instanceof Unsupported) return { error: err.message === "long" ? "long" : "unsupported" };
      throw err;
    }
    let at = 0;
    let count = 0;
    const node = (n) => {
      count += 1;
      if (count > MAX_NODES) throw new Unsupported("long");
      return n;
    };
    const take = (kind) => (tokens[at]?.kind === kind ? tokens[at++] : null);

    function args(depth) {
      const list = [];
      if (take(")")) return list;
      for (;;) {
        const t = tokens[at];
        list.push(t && t.kind !== "," && t.kind !== ")" ? expr(1, depth + 1) : node({ k: "empty" }));
        if (take(",")) continue;
        if (take(")")) return list;
        throw new Unsupported("syntax");
      }
    }

    function primary(depth) {
      const t = tokens[at++];
      if (!t) throw new Unsupported("syntax");
      switch (t.kind) {
        case "num": case "str": case "err": case "bool":
          return node({ k: "lit", s: t.s });
        case "atom":
          return node({ k: "atom", s: t.s });
        case "ref":
          return node({ k: t.range ? "atom" : "ref", s: t.s });
        case "(": {
          const inner = expr(1, depth + 1);
          if (!take(")")) throw new Unsupported("syntax");
          return node({ k: "paren", a: inner });
        }
        case "call": {
          at += 1; // the "("
          return node({ k: "call", name: t.s, args: args(depth) });
        }
        default:
          throw new Unsupported("syntax");
      }
    }

    function unary(depth) {
      if (depth > MAX_DEPTH) throw new Unsupported("deep");
      const t = tokens[at];
      if (t?.kind === "op" && (t.s === "+" || t.s === "-")) {
        at += 1;
        return node({ k: "un", op: t.s, a: expr(UNARY_PREC, depth + 1) });
      }
      return primary(depth);
    }

    function expr(minPrec, depth) {
      if (depth > MAX_DEPTH) throw new Unsupported("deep");
      let left = unary(depth);
      for (;;) {
        const t = tokens[at];
        if (t?.kind === "op" && t.s === "%") {
          at += 1;
          left = node({ k: "post", a: left });
          continue;
        }
        const prec = t?.kind === "op" ? PREC[t.s] : undefined;
        if (prec === undefined || prec < minPrec) return left;
        at += 1;
        left = node({ k: "bin", op: t.s, a: left, b: expr(prec + 1, depth + 1) });
      }
    }

    try {
      const root = expr(1, 0);
      if (at !== tokens.length) throw new Unsupported("syntax");
      return { root };
    } catch (err) {
      if (err instanceof Unsupported) return { error: err.message === "deep" ? "deep" : err.message === "long" ? "long" : "unsupported" };
      throw err;
    }
  }

  const childrenOf = (n) => (n.k === "bin" ? [n.a, n.b] : n.k === "call" ? n.args : n.a ? [n.a] : []);
  const isSettled = (n) => n.done !== undefined || n.k === "lit" || n.k === "atom" || n.k === "empty";

  // The text of the tree with every calculated part as its value; `mark` is wrapped in MARK_OPEN and MARK_CLOSE.
  function show(n, mark) {
    let s;
    if (n.done !== undefined) s = n.done;
    else if (n.k === "lit" || n.k === "atom" || n.k === "ref") s = n.s;
    else if (n.k === "empty") s = "";
    else if (n.k === "un") s = n.op + show(n.a, mark);
    else if (n.k === "post") s = show(n.a, mark) + "%";
    else if (n.k === "paren") s = "(" + show(n.a, mark) + ")";
    else if (n.k === "bin") s = show(n.a, mark) + n.op + show(n.b, mark);
    else s = n.name + "(" + n.args.map((a) => show(a, mark)).join(",") + ")";
    return n === mark ? MARK_OPEN + s + MARK_CLOSE : s;
  }

  // The first part, deepest and leftmost, that is not a value yet and whose own parts all are; null when the tree is a value.
  function next(n) {
    if (isSettled(n)) return null;
    for (const child of childrenOf(n)) {
      const found = next(child);
      if (found) return found;
    }
    return n;
  }

  // The text of an engine answer as a part of a formula: a number, TRUE or FALSE and an error as they are, a text in quotes.
  function literalOf(raw) {
    const s = String(raw);
    if (NUMBER_RE.test(s) || ERROR_RE.test(s) || s === "TRUE" || s === "FALSE") return s;
    return '"' + s.replaceAll('"', '""') + '"';
  }

  // ---- one evaluation -----------------------------------------------------------------------------------------

  const unquote = (name) => (name.startsWith("'") ? name.slice(1, -1).replaceAll("''", "'") : name);

  // `sheet` and `ref` of a reference node's text as seen from the sheet `from`.
  function splitRef(text, from) {
    const bang = text.lastIndexOf("!");
    return { sheet: bang < 0 ? from : unquote(text.slice(0, bang)), ref: text.slice(bang + 1).replaceAll("$", "").toUpperCase() };
  }

  // `evaluate(text, sheet)` answers the value of a formula text as the engine calculates it (null when it cannot);
  // `cellFormula(sheet, ref)` answers the formula text of a cell (without `=`) or "" for a cell that holds no formula.
  function createEvaluation({ formula, sheet, ref, evaluate, cellFormula }) {
    const keyOf = (s, r) => s.toLowerCase() + "!" + r;
    let frames = [];
    let steps = 0;

    function open(frameSheet, frameRef, text, into) {
      const parsed = parse(text);
      if (parsed.error) return { error: parsed.error };
      frames.push({ sheet: frameSheet, ref: frameRef, root: parsed.root, into });
      return {};
    }

    const top = () => frames[frames.length - 1];

    // Whether the next part is a reference to a cell with a formula that can be stepped into.
    function stepTarget() {
      const part = next(top().root);
      if (!part || part.k !== "ref" || frames.length >= MAX_FRAMES) return null;
      const at = splitRef(part.s, top().sheet);
      if (frames.some((f) => keyOf(f.sheet, f.ref) === keyOf(at.sheet, at.ref))) return null;
      const text = cellFormula(at.sheet, at.ref);
      return text ? { ...at, text, part } : null;
    }

    async function calculate(part) {
      if (steps >= MAX_STEPS) return { limit: true };
      steps += 1;
      if (part.k === "paren" && isSettled(part.a)) {
        part.done = part.a.k === "lit" || part.a.done !== undefined ? show(part.a) : show(part);
        return { ok: true };
      }
      let raw = null;
      try {
        raw = await evaluate(show(part), top().sheet);
      } catch {
        raw = null;
      }
      if (raw === null || raw === undefined) return { failed: true };
      // A blank cell stays a reference: the call that reads it knows what a blank is.
      part.done = part.k === "ref" && raw === "" ? part.s : literalOf(raw);
      return { ok: true };
    }

    function view() {
      const f = top();
      const part = next(f.root);
      const marked = show(f.root, part);
      const from = marked.indexOf(MARK_OPEN);
      const to = marked.indexOf(MARK_CLOSE);
      const plain = (s) => s.replace(MARK_OPEN, "").replace(MARK_CLOSE, "");
      return {
        reference: f.sheet + "!" + f.ref,
        before: from < 0 ? plain(marked) : marked.slice(0, from),
        mark: from < 0 ? "" : marked.slice(from + 1, to),
        after: from < 0 ? "" : plain(marked.slice(to + 1)),
        finished: part === null,
        nested: frames.length > 1,
        canStepIn: stepTarget() !== null,
        steps,
      };
    }

    function start() {
      frames = [];
      steps = 0;
      return open(sheet, ref, formula, null);
    }

    async function evaluateNext() {
      const part = next(top().root);
      return part ? calculate(part) : { ok: true };
    }

    function stepIn() {
      const target = stepTarget();
      return target ? open(target.sheet, target.ref, target.text, target.part) : { error: "none" };
    }

    // Calculates what is left of the cell stepped into and gives its value to the reference it was entered from.
    async function stepOut() {
      for (let part = next(top().root); part; part = next(top().root)) {
        const done = await calculate(part);
        if (!done.ok) return done;
      }
      const frame = frames.pop();
      frame.into.done = show(frame.root);
      return { ok: true };
    }

    return { start, view, evaluateNext, stepIn, stepOut };
  }

  host.__EASYOFFICE_SHEET_FORMULA_STEPS__ = {
    MAX_FORMULA_CHARS, MAX_TOKENS, MAX_NODES, MAX_DEPTH, MAX_STEPS, MAX_FRAMES, MARK_OPEN, MARK_CLOSE,
    parse, show, next, literalOf, createEvaluation,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
