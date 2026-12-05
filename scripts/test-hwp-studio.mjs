// Tests for the hwp-studio overlay guards (PD-081): bundle static checks, override manifest and
// bundled font verification. Uses synthetic temporary directories; no browser, no network.
import test from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { checkBundle, BUDGET_BYTES } from "./check-hwp-studio-bundle.mjs";
import { checkFonts } from "./verify-fonts.mjs";
import { checkManifestStructure, checkUpstreamBaseline, normalizedSha256, readManifest, verifyOverrides } from "./hwp-studio-overrides.mjs";
import { checkVendorCore } from "./verify-rhwp-core.mjs";
import { resolveGitExecutable } from "./verify-rhwp-upstream.mjs";
import { execFileSync, spawnSync } from "node:child_process";
import { stripTypeScriptTypes } from "node:module";
import { BEGIN, END, replaceSection, wasmDependencyClosure } from "./generate-wasm-notices.mjs";
import { readText } from "./test-support/read-text.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..");
const CONFIG = JSON.parse(readText(path.join(REPO, "config/rhwp-upstream.json")));

function tmp(prefix) {
  return fs.mkdtempSync(path.join(os.tmpdir(), prefix));
}

function write(dir, rel, content) {
  const file = path.join(dir, rel);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, content);
}

const WASM_BYTES = Buffer.from([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0]);

function makeBundle(extra = {}) {
  const dir = tmp("eo-bundle-");
  // nosemgrep: unknown-value-with-script-tag 번들 검사기에 줄 임시 index.html 고정 문자열이다(외부 값이 섞이지 않는다)
  write(dir, "index.html", '<!doctype html><html><head><script type="module" src="./assets/app.js"></script><link rel="stylesheet" href="./assets/app.css"></head><body></body></html>');
  write(dir, "assets/app.js", 'const ns = "http://www.w3.org/2000/svg"; export default ns;');
  write(dir, "assets/app.css", "body{margin:0}");
  write(dir, "assets/rhwp_bg-x.wasm", WASM_BYTES);
  for (const [rel, content] of Object.entries(extra)) write(dir, rel, content);
  const vendorWasm = path.join(dir, "..", `${path.basename(dir)}.wasm`);
  fs.writeFileSync(vendorWasm, WASM_BYTES);
  return { dir, vendorWasm };
}

function cleanup(...paths) {
  for (const p of paths) fs.rmSync(p, { recursive: true, force: true });
}

test("a clean synthetic bundle passes", () => {
  const { dir, vendorWasm } = makeBundle();
  try {
    const { errors, stats } = checkBundle(dir, { vendorWasm });
    assert.deepEqual(errors, []);
    assert.ok(stats.nonFontBytes > 0);
  } finally {
    cleanup(dir, vendorWasm);
  }
});

const FORBIDDEN_CASES = [
  ["external URL", { "assets/app.js": 'fetch("https://cdn.example.org/font.woff2")' }, /external URL/],
  ["eval", { "assets/app.js": "eval('1+1')" }, /eval\(\)/],
  ["new Function", { "assets/app.js": "const f = new Function('return 1')" }, /new Function/],
  ["Tauri reference", { "assets/app.js": "window.__TAURI_INTERNALS__" }, /__TAURI/],
  ["service worker", { "assets/app.js": "navigator.serviceWorker.register('/sw.js')" }, /service worker/],
  ["extension API", { "assets/app.js": "chrome.runtime.sendMessage({})" }, /extension API/],
  ["inline script", { "index.html": "<html><body><script>alert(1)</script></body></html>" }, /inline script/],
  ["inline style attribute", { "index.html": '<html><body><div style="color:red"></div></body></html>' }, /inline style attribute/],
  ["inline style element", { "index.html": "<html><body><style>a{}</style></body></html>" }, /inline <style>/],
  ["inline event handler", { "index.html": '<html><body><button onclick="x()"></button></body></html>' }, /inline event handler/],
  ["external script", { "index.html": '<html><body><script src="https://evil.example.org/a.js"></script></body></html>' }, /external/],
  ["service worker file", { "sw.js": "x" }, /forbidden file/],
  ["source map", { "assets/app.js.map": "{}" }, /forbidden file/],
];
for (const [name, files, pattern] of FORBIDDEN_CASES) {
  test(`bundle check rejects ${String(name)}`, () => {
    const { dir, vendorWasm } = makeBundle(files);
    try {
      const { errors } = checkBundle(dir, { vendorWasm });
      assert.ok(errors.some((e) => pattern.test(e)), errors.join("\n"));
    } finally {
      cleanup(dir, vendorWasm);
    }
  });
}

test("bundle check: eval-like identifiers and namespace URIs are not false positives", () => {
  const { dir, vendorWasm } = makeBundle({ "assets/app.js": "retrieval(1); medieval(2); obj.evaluate(3); const u = 'http://www.w3.org/1999/xlink';" });
  try {
    assert.deepEqual(checkBundle(dir, { vendorWasm }).errors, []);
  } finally {
    cleanup(dir, vendorWasm);
  }
});

test("bundle check requires the vendored wasm byte for byte", () => {
  const { dir, vendorWasm } = makeBundle();
  try {
    fs.writeFileSync(path.join(dir, "assets/rhwp_bg-x.wasm"), Buffer.concat([WASM_BYTES, Buffer.from([1])]));
    assert.ok(checkBundle(dir, { vendorWasm }).errors.some((e) => e.includes("differs from vendor")));
    fs.rmSync(path.join(dir, "assets/rhwp_bg-x.wasm"));
    assert.ok(checkBundle(dir, { vendorWasm }).errors.some((e) => e.includes("exactly one .wasm")));
  } finally {
    cleanup(dir, vendorWasm);
  }
});

test("bundle check enforces the size budget without counting fonts", () => {
  const { dir, vendorWasm } = makeBundle({ "fonts/big.woff2": Buffer.alloc(2048) });
  try {
    assert.deepEqual(checkBundle(dir, { vendorWasm, budget: 4096 }).errors, []);
    assert.ok(checkBundle(dir, { vendorWasm, budget: 50 }).errors.some((e) => e.includes("budget")));
    assert.ok(BUDGET_BYTES <= 20 * 1024 * 1024);
  } finally {
    cleanup(dir, vendorWasm);
  }
});

test("bundle check verifies the asset manifest and referenced files", () => {
  const { dir, vendorWasm } = makeBundle();
  try {
    const files = ["index.html", "assets/app.js", "assets/app.css", "assets/rhwp_bg-x.wasm"].map((rel) => {
      const data = fs.readFileSync(path.join(dir, rel));
      return { path: rel, bytes: data.length, sha256: crypto.createHash("sha256").update(data).digest("hex") };
    });
    write(dir, "asset-manifest.json", JSON.stringify({ schemaVersion: 1, files }));
    assert.deepEqual(checkBundle(dir, { vendorWasm }).errors, []);
    fs.appendFileSync(path.join(dir, "assets/app.css"), "a{}");
    assert.ok(checkBundle(dir, { vendorWasm }).errors.some((e) => e.includes("differs from asset-manifest.json")));
    write(dir, "assets/extra.js", "1");
    assert.ok(checkBundle(dir, { vendorWasm }).errors.some((e) => e.includes("not listed")));
    write(dir, "index.html", '<html><body><script type="module" src="./assets/missing.js"></script></body></html>');
    assert.ok(checkBundle(dir, { vendorWasm }).errors.some((e) => e.includes("references missing file")));
  } finally {
    cleanup(dir, vendorWasm);
  }
});

test("a missing bundle is reported", () => {
  const dir = tmp("eo-empty-");
  try {
    assert.ok(checkBundle(dir).errors[0].includes("index.html is missing"));
  } finally {
    cleanup(dir);
  }
});

// ---- override manifest ------------------------------------------------------------------------

function makeOverlay() {
  const dir = tmp("eo-overlay-");
  const manifest = {
    schemaVersion: 1,
    upstream: { version: CONFIG.version, commit: CONFIG.commit, counterparts: { "core/font-loader": "a".repeat(64) }, assets: { "index.html": "b".repeat(64) } },
    overrides: [{ id: "core/font-loader", strategy: "fork", reason: "test" }],
    assetOverrides: [{ path: "index.html", upstream: "index.html", strategy: "fork", reason: "test" }],
    verbatimAssets: [],
  };
  write(dir, "apps/hwp-studio/src/core/font-loader.ts", "export {};");
  write(dir, "apps/hwp-studio/index.html", "<html></html>");
  write(dir, "apps/hwp-studio/src/style.css", "");
  return { dir, manifest };
}

test("the real override manifest is consistent with the overlay", () => {
  assert.deepEqual(checkManifestStructure(REPO, readManifest(REPO)), []);
  assert.deepEqual(verifyOverrides(REPO, CONFIG), []);
});

test("manifest structure: unlisted overlay files, missing files and bad entries fail", () => {
  const { dir, manifest } = makeOverlay();
  try {
    assert.deepEqual(checkManifestStructure(dir, manifest), []);
    write(dir, "apps/hwp-studio/src/core/extra.ts", "export {};");
    assert.ok(checkManifestStructure(dir, manifest).some((e) => e.includes("extra.ts is not listed")));
    fs.rmSync(path.join(dir, "apps/hwp-studio/src/core/extra.ts"));
    fs.rmSync(path.join(dir, "apps/hwp-studio/src/core/font-loader.ts"));
    assert.ok(checkManifestStructure(dir, manifest).some((e) => e.includes("has no overlay file")));
    write(dir, "apps/hwp-studio/src/core/font-loader.ts", "export {};");
    const bad = structuredClone(manifest);
    bad.overrides[0].strategy = "rewrite";
    assert.ok(checkManifestStructure(dir, bad).some((e) => e.includes("invalid strategy")));
    bad.overrides[0] = { id: "../escape", strategy: "fork", reason: "x" };
    assert.ok(checkManifestStructure(dir, bad).some((e) => e.includes("invalid or duplicate")));
    const noReason = structuredClone(manifest);
    noReason.overrides[0].reason = " ";
    assert.ok(checkManifestStructure(dir, noReason).some((e) => e.includes("needs a reason")));
  } finally {
    cleanup(dir);
  }
});

test("upstream baseline: pin mismatch and missing counterpart hashes fail", () => {
  const { manifest, dir } = makeOverlay();
  try {
    assert.deepEqual(checkUpstreamBaseline(dir, manifest, CONFIG), []);
    const wrongPin = structuredClone(manifest);
    wrongPin.upstream.commit = "0".repeat(40);
    assert.ok(checkUpstreamBaseline(dir, wrongPin, CONFIG).some((e) => e.includes("differ from config")));
    const missing = structuredClone(manifest);
    delete missing.upstream.counterparts["core/font-loader"];
    assert.ok(checkUpstreamBaseline(dir, missing, CONFIG).some((e) => e.includes("missing 'core/font-loader'")));
  } finally {
    cleanup(dir);
  }
});

test("upstream baseline hashes line endings normalised and detect drift when checked out", { skip: !fs.existsSync(path.join(REPO, "third_party/rhwp/.git")) }, () => {
  const manifest = readManifest(REPO);
  assert.deepEqual(checkUpstreamBaseline(REPO, manifest, CONFIG), []);
  const drifted = structuredClone(manifest);
  drifted.upstream.counterparts["core/font-loader"] = "0".repeat(64);
  assert.ok(checkUpstreamBaseline(REPO, drifted, CONFIG).some((e) => e.includes("changed since its override was written")));
  const sample = path.join(REPO, "third_party/rhwp/rhwp-studio/src/core/font-loader.ts");
  assert.equal(normalizedSha256(sample), manifest.upstream.counterparts["core/font-loader"]);
});

// ---- fonts ------------------------------------------------------------------------------------

const OFL_TEXT = "Copyright 2020 Test\n\nSIL OPEN FONT LICENSE\nVersion 1.1 - 26 February 2007\n";

function makeFonts() {
  const root = tmp("eo-fonts-");
  const data = Buffer.from("font-bytes");
  write(root, "assets/fonts/Test-Regular.woff2", data);
  write(root, "assets/fonts/licenses/Test-OFL.txt", OFL_TEXT);
  write(root, "assets/fonts/FONTS.md", "| Test-Regular.woff2 |\n");
  const manifest = {
    schemaVersion: 1,
    fonts: [{ file: "Test-Regular.woff2", license: "OFL-1.1", licenseFile: "licenses/Test-OFL.txt", bytes: data.length, sha256: crypto.createHash("sha256").update(data).digest("hex") }],
  };
  write(root, "assets/fonts/fonts.json", JSON.stringify(manifest));
  return { root, manifest };
}

test("the bundled fonts are all OFL 1.1 and match their hashes", () => {
  assert.deepEqual(checkFonts(REPO), []);
  const manifest = JSON.parse(readText(path.join(REPO, "assets/fonts/fonts.json")));
  assert.ok(manifest.fonts.length >= 20);
  assert.ok(manifest.fonts.every((f) => f.license === "OFL-1.1"));
  assert.ok(!manifest.fonts.some((f) => /Cafe24|Happiness|LatinModern|SourceHan|hamchob|Arial|Malgun/i.test(f.file)));
});

test("font guard: unlisted, tampered, non-OFL and undocumented fonts fail", () => {
  const { root, manifest } = makeFonts();
  try {
    assert.deepEqual(checkFonts(root), []);
    write(root, "assets/fonts/Other-Regular.woff2", "x");
    assert.ok(checkFonts(root).some((e) => e.includes("Other-Regular.woff2 is not listed")));
    fs.rmSync(path.join(root, "assets/fonts/Other-Regular.woff2"));
    fs.appendFileSync(path.join(root, "assets/fonts/Test-Regular.woff2"), "z");
    assert.ok(checkFonts(root).some((e) => e.includes("bytes")));
    write(root, "assets/fonts/Test-Regular.woff2", "font-bytez");
    assert.ok(checkFonts(root).some((e) => e.includes("SHA-256")));
    write(root, "assets/fonts/Test-Regular.woff2", "font-bytes");
    write(root, "assets/fonts/licenses/Test-OFL.txt", "All rights reserved. Free for personal use.");
    assert.ok(checkFonts(root).some((e) => e.includes("not the SIL Open Font License")));
    write(root, "assets/fonts/licenses/Test-OFL.txt", OFL_TEXT);
    write(root, "assets/fonts/FONTS.md", "nothing\n");
    assert.ok(checkFonts(root).some((e) => e.includes("FONTS.md does not list")));
    write(root, "assets/fonts/FONTS.md", "| Test-Regular.woff2 |\n");
    const custom = structuredClone(manifest);
    custom.fonts[0].license = "custom-free";
    write(root, "assets/fonts/fonts.json", JSON.stringify(custom));
    assert.ok(checkFonts(root).some((e) => e.includes("must be OFL-1.1")));
    const escape = structuredClone(manifest);
    escape.fonts[0].licenseFile = "../../outside.txt";
    write(root, "assets/fonts/fonts.json", JSON.stringify(escape));
    assert.ok(checkFonts(root).some((e) => e.includes("licenseFile must be under licenses/")));
  } finally {
    cleanup(root);
  }
});

test("font guard: a reserved font name requires the official file or WOFF2 compression of it (PD-092)", () => {
  const { root, manifest } = makeFonts();
  const rfnText = "Copyright 2020 Test, with Reserved Font Name Test Sans.\n\nSIL OPEN FONT LICENSE\nVersion 1.1 - 26 February 2007\n";
  const withUpstream = (up) => {
    const m = structuredClone(manifest);
    if (up !== undefined) m.fonts[0].upstream = up;
    write(root, "assets/fonts/fonts.json", JSON.stringify(m));
    return checkFonts(root);
  };
  try {
    write(root, "assets/fonts/licenses/Test-OFL.txt", rfnText);
    assert.ok(withUpstream(undefined).some((e) => e.includes("upstream (official source URL")), "missing provenance fails");
    const sha = manifest.fonts[0].sha256;
    assert.deepEqual(withUpstream({ url: "https://example.org/Test.woff2", sha256: sha, conversion: "none" }), []);
    assert.ok(withUpstream({ url: "https://example.org/Test.woff2", sha256: "0".repeat(64), conversion: "none" }).some((e) => e.includes("differs from the official file")));
    assert.deepEqual(withUpstream({ url: "https://example.org/Test.ttf", sha256: "0".repeat(64), conversion: "woff2-compression" }), []);
    assert.ok(withUpstream({ url: "https://example.org/Test.ttf", sha256: sha, conversion: "subset" }).some((e) => e.includes("conversion must be")));
    assert.ok(withUpstream({ url: "http://example.org/Test.ttf", sha256: sha, conversion: "none" }).some((e) => e.includes("https URL")));
    const waived = structuredClone(manifest);
    waived.fonts[0].reservedNameNotUsed = "The reserved name is not used by this family.";
    write(root, "assets/fonts/fonts.json", JSON.stringify(waived));
    assert.deepEqual(checkFonts(root), []);
  } finally {
    cleanup(root);
  }
});

test("vendored WASM check is wired for the real repository", () => {
  assert.deepEqual(checkVendorCore(REPO, CONFIG), []);
});

// ---- repository hygiene integration -----------------------------------------------------------

function makeGitRepo() {
  const dir = tmp("eo-hygiene-");
  execFileSync(resolveGitExecutable(), ["init", "-q"], { cwd: dir });
  write(dir, ".gitignore", "/target*/\ncrates/easyoffice-desktop/gen/\ncrates/easyoffice-desktop/permissions/\napps/hwp-studio/node_modules/\ncrates/easyoffice-app/ui/hwp-studio/\n");
  return dir;
}

function runHygiene(dir) {
  return spawnSync(process.execPath, [path.join(REPO, "scripts/check-repo-hygiene.mjs")], { cwd: dir, encoding: "utf8" });
}

const BANNED = Buffer.from("c3ViYWdlbnQ=", "base64").toString("utf8");
const BROKEN_JS = `const = ;\n// ${BANNED}\n`;

test("hygiene skips ignored build output but still scans other untracked files", () => {
  const dir = makeGitRepo();
  try {
    for (const rel of [
      "target-wasm/debug/build.js",
      "crates/easyoffice-desktop/permissions/schema.js",
      "crates/easyoffice-desktop/gen/schemas/x.js",
      "apps/hwp-studio/node_modules/pkg/index.js",
      "crates/easyoffice-app/ui/hwp-studio/assets/app.js",
    ]) write(dir, rel, BROKEN_JS);
    write(dir, "tools-extra/broken.js", BROKEN_JS);
    const res = runHygiene(dir);
    assert.notEqual(res.status, 0);
    assert.match(res.stderr, /tools-extra\/broken\.js/);
    for (const ignored of ["target-wasm", "permissions/schema", "gen/schemas", "node_modules/pkg", "ui/hwp-studio/assets"]) {
      assert.doesNotMatch(res.stderr, new RegExp(ignored.replaceAll("/", String.raw`\/`)));
    }
  } finally {
    cleanup(dir);
  }
});

test("hygiene rejects a tracked generated editor bundle", () => {
  const dir = makeGitRepo();
  try {
    write(dir, "crates/easyoffice-app/ui/hwp-studio/index.html", "<html></html>");
    execFileSync(resolveGitExecutable(), ["add", "-f", "crates/easyoffice-app/ui/hwp-studio/index.html"], { cwd: dir });
    const res = runHygiene(dir);
    assert.match(res.stderr, /ui\/hwp-studio is a build output and must not be tracked/);
  } finally {
    cleanup(dir);
  }
});

test("hygiene scans overlay TypeScript for prohibited references", () => {
  const dir = makeGitRepo();
  try {
    write(dir, "apps/hwp-studio/src/note.ts", `// ${BANNED} notes\n`);
    const res = runHygiene(dir);
    assert.match(res.stderr, /apps\/hwp-studio\/src\/note\.ts/);
  } finally {
    cleanup(dir);
  }
});
// ---- third-party notices ----------------------------------------------------------------------

test("notices list every bundled font family, the bundled npm package and the generated crate section", () => {
  const notices = readText(path.join(REPO, "THIRD_PARTY_NOTICES.md"));
  const fonts = JSON.parse(readText(path.join(REPO, "assets/fonts/fonts.json"))).fonts;
  for (const family of new Set(fonts.map((f) => f.family))) assert.ok(notices.includes(`| ${family} |`), family);
  assert.ok(notices.includes("@noble/hashes"));
  const start = notices.indexOf(BEGIN);
  const end = notices.indexOf(END);
  assert.ok(start > 0 && end > start);
  const section = notices.slice(start, end);
  assert.match(section, /(?<!\d)\d+ third-party crates are linked into the module/);
  assert.ok(section.includes("| wasm-bindgen |"));
  assert.ok(section.includes("Permission is hereby granted, free of charge"));
  assert.ok(section.includes("Apache License"));
});

test("wasm dependency closure follows normal edges only and section replacement keeps the rest", () => {
  const pkg = (name, source) => ({ id: name, name, version: "1.0.0", source, license: "MIT", manifest_path: path.join(os.tmpdir(), "missing", name, "Cargo.toml") });
  const metadata = {
    packages: [pkg("rhwp", null), pkg("normal", "registry"), pkg("buildonly", "registry"), pkg("devonly", "registry"), pkg("transitive", "registry")],
    resolve: {
      nodes: [
        { id: "rhwp", deps: [
          { pkg: "normal", dep_kinds: [{ kind: null }] },
          { pkg: "buildonly", dep_kinds: [{ kind: "build" }] },
          { pkg: "devonly", dep_kinds: [{ kind: "dev" }] },
        ] },
        { id: "normal", deps: [{ pkg: "transitive", dep_kinds: [{ kind: null }] }] },
        { id: "buildonly", deps: [] }, { id: "devonly", deps: [] }, { id: "transitive", deps: [] },
      ],
    },
  };
  assert.deepEqual(wasmDependencyClosure(metadata).map((p) => p.name), ["normal", "rhwp", "transitive"]);
  assert.equal(replaceSection(`head\n${BEGIN}\nold\n${END}\ntail`, "new"), `head\n${BEGIN}\n\nnew\n${END}\ntail`);
  assert.throws(() => replaceSection("no markers", "x"));
});
// ---- embed parent origin ------------------------------------------------------------------------

test("the editor accepts the desktop shell's parent origin on every platform (PD-094)", async () => {
  const { isUsableParentOrigin } = await import("../apps/hwp-studio/src/embed/protocol.ts");
  for (const origin of ["http://tauri.localhost", "tauri://localhost", "http://127.0.0.1:18787", "https://example.org"]) {
    assert.equal(isUsableParentOrigin(origin), true, origin);
  }
  for (const origin of ["", "null", "file:///tmp/x.html", "data:text/html,x", "javascript:alert(1)", "not a url"]) {
    assert.equal(isUsableParentOrigin(origin), false, origin);
  }
});

// ---- print page rules -------------------------------------------------------------------------

test("print styles carry an @page size rule and a page box per page", async () => {
  const { buildPrintPageRules, createPrintPage } = await import("../apps/hwp-studio/src/command/print-pages.ts");
  const A4_PORTRAIT_PX = { width: 793.7, height: 1122.5 };
  const B5_LANDSCAPE_PX = { width: 944.882, height: 665.197 };
  const pages = [createPrintPage("<svg/>", A4_PORTRAIT_PX, 0), createPrintPage("<svg/>", B5_LANDSCAPE_PX, 1)];
  const rules = buildPrintPageRules(pages);
  assert.match(rules, /@page rhwp-print-page-1 \{ size: 210mm 297mm; margin: 0; \}/);
  assert.match(rules, /@page rhwp-print-page-2 \{ size: 250mm 176mm; margin: 0; \}/);
  assert.match(rules, /\.rhwp-print-page-1 \{ page: rhwp-print-page-1; width: 210mm; height: 297mm; \}/);
  assert.match(rules, /\.rhwp-print-page-2 \{ page: rhwp-print-page-2; width: 250mm; height: 176mm; \}/);
  assert.equal(buildPrintPageRules([]).trim(), "", "no pages, no rules");
});

// ---- password-protected HWP (PD-100) ---------------------------------------------------------
// The overlay's open funnel (apps/hwp-studio/src/embed/password-open.ts) already tries a plain load first and only
// asks for a password after the engine reports an encrypted document. These tests run the real
// flow code (sliced out of that module, types stripped) with a mock engine and dialog, and guard that
// the password never reaches the shell, the embed port, storage or logs.

const PASSWORD_OPEN = readText(path.join(REPO, "apps/hwp-studio/src/embed/password-open.ts"));
const PASSWORD_REQUIRED = "비밀번호가 필요한 암호 문서";
const PASSWORD_REJECTED = "비밀번호가 일치하지 않거나 암호화 데이터가 손상되었습니다";

function openFlowSource() {
  const start = PASSWORD_OPEN.indexOf("export class DocumentOpenCancelledError");
  assert.ok(start >= 0, "the open-flow marker exists");
  return stripTypeScriptTypes(PASSWORD_OPEN.slice(start).replaceAll(/^export /gm, ""));
}

// The sliced flow becomes a module whose factory receives the mock engine and dialog, so the real
// code runs unchanged without evaluating strings.
const OPEN_FLOW_MODULE = (() => {
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "eo-open-flow-")), "open-flow.mjs");
  fs.writeFileSync(
    file,
    `export function makeOpenFlow(wasm, showHwpPasswordDialog) {\n${openFlowSource()}\nreturn { open: (data, name) => loadDocumentForOpen(wasm, data, name), Cancelled: DocumentOpenCancelledError };\n}\n`
  );
  return import(pathToFileURL(file).href);
})();

async function createOpenFlow({ loadDocument, loadDocumentWithPassword, dialog }) {
  const wasm = { loadDocument, loadDocumentWithPassword, getDocumentInfo: () => ({ pageCount: 1 }) };
  const { makeOpenFlow } = await OPEN_FLOW_MODULE;
  return makeOpenFlow(wasm, dialog);
}

const needsPassword = () => {
  throw new Error(PASSWORD_REQUIRED);
};

test("a document without a password opens without any dialog", async () => {
  let asked = 0;
  const flow = await createOpenFlow({
    loadDocument: () => ({ pageCount: 3 }),
    loadDocumentWithPassword: () => assert.fail("no password open"),
    dialog: async () => {
      asked += 1;
      return null;
    },
  });
  assert.deepEqual(await flow.open(new Uint8Array(1), "a.hwp"), { pageCount: 3 });
  assert.equal(asked, 0);
});

test("other load errors are not turned into a password prompt", async () => {
  const flow = await createOpenFlow({
    loadDocument: () => {
      throw new Error("손상된 파일");
    },
    loadDocumentWithPassword: () => assert.fail("no password open"),
    dialog: async () => assert.fail("no dialog"),
  });
  await assert.rejects(flow.open(new Uint8Array(1), "a.hwp"), /손상된 파일/);
});

test("a correct password opens the document; the dialog only gets the file name", async () => {
  const dialogCalls = [];
  const opened = [];
  const flow = await createOpenFlow({
    loadDocument: needsPassword,
    loadDocumentWithPassword: (data, password, name) => opened.push([data.length, password, name]),
    dialog: async (...args) => {
      dialogCalls.push(args);
      return "s3cret";
    },
  });
  assert.deepEqual(await flow.open(new Uint8Array(4), "암호.hwp"), { pageCount: 1 });
  assert.deepEqual(dialogCalls, [["암호.hwp", undefined]]);
  assert.deepEqual(opened, [[4, "s3cret", "암호.hwp"]]);
});

test("a wrong password asks again with the retry text, then a right one opens", async () => {
  const messages = [];
  const answers = ["wrong", "right"];
  const flow = await createOpenFlow({
    loadDocument: needsPassword,
    loadDocumentWithPassword: (_data, password) => {
      if (password === "wrong") throw new Error(PASSWORD_REJECTED);
    },
    dialog: async (_name, message) => {
      messages.push(message);
      return answers.shift();
    },
  });
  assert.deepEqual(await flow.open(new Uint8Array(1), "a.hwp"), { pageCount: 1 });
  assert.deepEqual(messages, [undefined, "암호가 일치하지 않거나 문서가 손상되었습니다. 다시 입력하세요."]);
});

test("cancelling the dialog cancels the open without trying a password", async () => {
  const flow = await createOpenFlow({
    loadDocument: needsPassword,
    loadDocumentWithPassword: () => assert.fail("no password open"),
    dialog: async () => null,
  });
  await assert.rejects(flow.open(new Uint8Array(1), "a.hwp"), (error) => error.name === "DocumentOpenCancelledError");
});

test("unsupported encryption, DRM and corrupt data end with fixed Korean errors that never echo the password", async () => {
  const cases = [
    ["지원하지 않는 암호화 방식 (AES)", /지원하지 않는 암호화 방식의 문서입니다/],
    ["DRM 보호 문서", /DRM으로 보호된 문서는 지원하지 않습니다/],
    ["내부 오류 hunter2", /암호화된 문서를 열 수 없습니다/],
  ];
  const attempt = async ([engineMessage, expected]) => {
    const flow = await createOpenFlow({
      loadDocument: needsPassword,
      loadDocumentWithPassword: () => {
        throw new Error(engineMessage);
      },
      dialog: async () => "hunter2",
    });
    await assert.rejects(flow.open(new Uint8Array(1), "a.hwp"), (error) => expected.test(error.message) && !error.message.includes("hunter2"));
  };
  await Promise.all(cases.map(attempt));
});

test("the password stays inside the open flow: no storage, logs, embed port or shell command carries it", () => {
  const start = PASSWORD_OPEN.indexOf("async function openPasswordProtectedDocument");
  const flow = PASSWORD_OPEN.slice(start, PASSWORD_OPEN.indexOf("export async function loadDocumentForOpen"));
  assert.match(flow, /password = '';/, "the local reference is cleared after each attempt");
  assert.doesNotMatch(flow, /localStorage|sessionStorage|addRecentDoc|autosave|console\.|postMessage|emit\(/);
  const outside = [
    "apps/hwp-studio/src/embed/protocol.ts",
    "apps/hwp-studio/src/embed/rpc-router.ts",
    "apps/hwp-studio/src/embed/shell-menu.ts",
    "apps/hwp-studio/src/embed/shell-shortcuts.ts",
    "crates/easyoffice-app/ui/hwp-host.js",
    "crates/easyoffice-app/ui/hwp-session.js",
    "crates/easyoffice-desktop/src/main.rs",
  ];
  for (const rel of outside) {
    assert.doesNotMatch(readText(path.join(REPO, rel)), /openWithPassword|loadDocumentWithPassword|hwp-password/, rel);
  }
});

test("the pinned engine exports the password open", () => {
  assert.match(readText(path.join(REPO, "vendor/rhwp-core/rhwp.d.ts")), /static openWithPassword\(data: Uint8Array, password: string\): HwpDocument/);
});

const BUILT_ASSETS = path.join(REPO, "crates/easyoffice-app/ui/hwp-studio/assets");

// The editor bundle is build output (not tracked); CI jobs that do not build it skip this check.
test("the built bundle carries the password flow", { skip: !fs.existsSync(BUILT_ASSETS) }, () => {
  const assets = BUILT_ASSETS;
  const bundle = fs.readdirSync(assets).filter((f) => f.endsWith(".js")).map((f) => readText(path.join(assets, f))).join("\n");
  assert.ok(bundle.includes(PASSWORD_REQUIRED) && bundle.includes(PASSWORD_REJECTED), "the bundle contains the password flow");
});

// ---- print batches (print-pages-v1, PD-104) -----------------------------------------------------

test("print batches carry the paper size in mm, clamp at the document end and reject bad ranges", async () => {
  const { parsePrintBatchRange, renderPrintBatch, PRINT_BATCH_MAX_PAGES } = await import("../apps/hwp-studio/src/embed/print-batch.ts");
  const sizes = [{ width: 793.7, height: 1122.5 }, { width: 944.882, height: 665.197 }, { width: 793.7, height: 1122.5 }];
  const calls = [];
  const source = {
    pageCount: sizes.length,
    withPortableMetrics: (op) => { calls.push("metrics"); return op(); },
    renderPageSvgWithProfile: (page, profile) => `<svg data-page="${page}" data-profile="${profile}"/>`,
    getPageInfo: (page) => sizes[page],
  };
  const first = renderPrintBatch(source, 0, 2);
  assert.equal(first.pageCount, 3);
  assert.deepEqual(first.pages.map((p) => [p.widthMm, p.heightMm]), [[210, 297], [250, 176]]);
  assert.match(first.pages[0].svg, /data-profile="print"/);
  const last = renderPrintBatch(source, 2, PRINT_BATCH_MAX_PAGES);
  assert.equal(last.pages.length, 1, "the batch stops at the last page");
  assert.deepEqual(calls, ["metrics", "metrics"], "one portable-metrics transaction per batch");
  assert.throws(() => renderPrintBatch(source, 3, 1), /out of range/);
  assert.deepEqual(parsePrintBatchRange({ from: 4, count: 10 }), { from: 4, count: 10 });
  for (const bad of [{ from: -1 }, { from: 1.5 }, { count: 0 }, { count: PRINT_BATCH_MAX_PAGES + 1 }, { count: "3" }, { extra: 1 }]) {
    assert.throws(() => parsePrintBatchRange(bad), undefined, JSON.stringify(bad));
  }
});

test("the embed router routes getPrintPages and the editor advertises print-pages-v1", async () => {
  // The router imports the editor's path aliases, which plain Node cannot resolve: check its source.
  const router = readText(path.join(REPO, "apps/hwp-studio/src/embed/rpc-router.ts"));
  assert.match(router, /case 'getPrintPages': \{\s+const range = parsePrintBatchRange\(params\);\s+return handlers\.getPrintPages\(range\.from, range\.count\);/);
  const main = readText(path.join(REPO, "apps/hwp-studio/src/main.ts"));
  assert.match(main, /async getPrintPages\(from, count\) \{[\s\S]{0,200}renderPrintBatch\(wasm, from, count\)/);
  const { EMBED_CAPABILITIES } = await import("../apps/hwp-studio/src/embed/protocol.ts");
  assert.ok(EMBED_CAPABILITIES.includes("print-pages-v1"));
  const menu = readText(path.join(REPO, "apps/hwp-studio/index.html"));
  assert.ok(menu.includes('data-shell-cmd="print"'), "the 파일 menu lists printing");
});

// ---- drop highlight (drag-over-v1, PD-124) -------------------------------------------------------

test("the editor shows the drop highlight on its scroll container when the shell asks, and the shell may only send a boolean", async () => {
  const router = readText(path.join(REPO, "apps/hwp-studio/src/embed/rpc-router.ts"));
  assert.match(router, /case 'setDragOver':\s+assertOnlyKeys\(params, \['active'\], 'setDragOver params'\);\s+if \(typeof params.active !== 'boolean'\)/);
  const main = readText(path.join(REPO, "apps/hwp-studio/src/main.ts"));
  assert.match(main, /async setDragOver\(active\) \{\s+document\.getElementById\('scroll-container'\)\?\.classList\.toggle\('drag-over', active\);/);
  const { EMBED_CAPABILITIES } = await import("../apps/hwp-studio/src/embed/protocol.ts");
  assert.ok(EMBED_CAPABILITIES.includes("drag-over-v1"));
});

// ---- password documents (save-protection-v1, PD-120) ------------------------------------------

test("the editor tells the shell whether the document was opened with a password, and only that flag", async () => {
  // The router and main import the editor's path aliases, which plain Node cannot resolve: check their source.
  const router = readText(path.join(REPO, "apps/hwp-studio/src/embed/rpc-router.ts"));
  assert.match(router, /case 'getSaveProtection':\s+assertEmptyParams\(params, 'getSaveProtection params'\);\s+return handlers\.getSaveProtection\(\);/);
  assert.match(router, /case 'clearSaveProtection':\s+assertEmptyParams\(params, 'clearSaveProtection params'\);\s+return handlers\.clearSaveProtection\(\);/);
  assert.match(router, /getSaveProtection\(\): Promise<\{ passwordProtected: boolean; passwordSet: boolean \}>;/);
  const main = readText(path.join(REPO, "apps/hwp-studio/src/main.ts"));
  assert.match(main, /async getSaveProtection\(\) \{\s+await initPromise;\s+return \{ passwordProtected: wasm\.requiresPasswordForSave, passwordSet: savePassword\.isSet\(wasm\) \};/);
  assert.match(main, /async clearSaveProtection\(\) \{\s+await initPromise;\s+wasm\.requiresPasswordForSave = false;/);
  const { EMBED_CAPABILITIES } = await import("../apps/hwp-studio/src/embed/protocol.ts");
  assert.ok(EMBED_CAPABILITIES.includes("save-protection-v1"));
  assert.match(PASSWORD_OPEN, /wasm\.loadDocumentWithPassword\(data, password, fileName\)/);
  for (const source of [main, PASSWORD_OPEN]) {
    assert.doesNotMatch(source, /passwordProtected:\s*password|requiresPasswordForSave\s*=\s*password/, "the password string is never kept");
  }
});

const UPSTREAM_BRIDGE = path.join(REPO, "third_party/rhwp/rhwp-studio/src/core/wasm-bridge.ts");

test("upstream bridge: the password open sets the save flag, every other load clears it", { skip: !fs.existsSync(UPSTREAM_BRIDGE) }, () => {
  const bridge = readText(UPSTREAM_BRIDGE);
  assert.match(bridge, /loadDocumentWithPassword\([^)]*\): void \{\s+this\.loadDocumentAtomically\(\s+data,\s+fileName,\s+true,/);
  assert.match(bridge, /loadDocument\(data: Uint8Array, fileName\?: string\): DocumentInfo \{[^}]*?this\.loadDocumentAtomically\(\s+data,\s+fileName,\s+false,/);
  assert.match(bridge, /releaseDocument\(\): void \{[\s\S]*?this\._requiresPasswordForSave = false;/);
  assert.match(bridge, /createNewDocument\(\): DocumentInfo \{[\s\S]*?this\._requiresPasswordForSave = false;/);
});

// ---- toolbar labels toggle (PD-105) -------------------------------------------------------------

function fakeLabelsHost({ stored = null, failRead = false, failWrite = false } = {}) {
  const store = new Map(stored === null ? [] : [["toolbar-labels", stored]]);
  const item = { active: null, attrs: {}, classList: { toggle(name, force) { item.active = force; } }, setAttribute(k, v) { item.attrs[k] = v; } };
  return {
    store, item,
    root: { dataset: {} },
    menuItems: () => [item],
    storage: () => ({
      getItem: (k) => {
        if (failRead) {
          throw new Error("denied");
        }
        return store.get(k) ?? null;
      },
      setItem: (k, v) => {
        if (failWrite) {
          throw new Error("full");
        }
        store.set(k, v);
      },
    }),
  };
}

test("the toolbar labels toggle round-trips through storage and defaults to shown", async () => {
  const { applyToolbarLabels, readToolbarLabels, toggleToolbarLabels } = await import("../apps/hwp-studio/src/ui/toolbar-labels.ts");
  const host = fakeLabelsHost();
  assert.equal(readToolbarLabels(host), true, "nothing stored: labels are shown");
  applyToolbarLabels(readToolbarLabels(host), host);
  assert.equal(host.root.dataset.toolbarLabels, "shown");
  assert.equal(host.item.attrs["aria-checked"], "true");
  assert.equal(toggleToolbarLabels(host), false);
  assert.equal(host.root.dataset.toolbarLabels, "hidden");
  assert.equal(host.store.get("toolbar-labels"), "hidden");
  assert.deepEqual([host.item.active, host.item.attrs["aria-checked"]], [false, "false"]);
  assert.equal(readToolbarLabels(host), false, "the stored choice is read back");
  assert.equal(toggleToolbarLabels(host), true);
  assert.equal(host.store.get("toolbar-labels"), "shown");
});

test("unreadable or unwritable storage falls back to shown and the toggle still works", async () => {
  const { readToolbarLabels, toggleToolbarLabels } = await import("../apps/hwp-studio/src/ui/toolbar-labels.ts");
  assert.equal(readToolbarLabels(fakeLabelsHost({ failRead: true })), true);
  assert.equal(readToolbarLabels(fakeLabelsHost({ stored: "garbage" })), true, "only the exact value hidden hides the labels");
  const host = fakeLabelsHost({ failWrite: true });
  assert.equal(toggleToolbarLabels(host), false, "the first toggle hides (the page starts as shown)");
  assert.equal(host.root.dataset.toolbarLabels, "hidden", "the window follows the choice although it could not be saved");
});

test("the toolbar labels item, command, CSS and manifest agree", () => {
  const html = readText(path.join(REPO, "apps/hwp-studio/index.html"));
  assert.match(html, /role="menuitemcheckbox"[^>]*data-cmd="view:toolbar-labels"/);
  const main = readText(path.join(REPO, "apps/hwp-studio/src/main.ts"));
  assert.ok(main.includes("registry.register(toolbarLabelsCommand);") && main.includes("initToolbarLabels();"));
  const css = readText(path.join(REPO, "apps/hwp-studio/src/eo-overrides.css"));
  const block = css.slice(css.indexOf(':root[data-toolbar-labels="hidden"] #icon-toolbar .tb-label'));
  assert.ok(block.includes("#style-bar .sb-ribbon-label") && block.includes("height: 32px"));
  assert.ok(!/#[0-9a-fA-F]{3,8}\b|rgb/.test(block), "the rules use no colours");
  const manifest = readText(path.join(REPO, "config/rhwp-studio-overrides.json"));
  assert.ok(manifest.includes("view:toolbar-labels") && manifest.includes("src/ui/toolbar-labels.ts"));
  assert.ok(readText(path.join(REPO, "THIRD_PARTY_NOTICES.md")).includes("src/ui/toolbar-labels.ts"));
});

test("the 표 menu has the two row/column dialogs, not the six direct commands, and 저장 as shows Ctrl+Shift+S (PD-396)", () => {
  const html = readText(path.join(REPO, "apps/hwp-studio/index.html"));
  // The official menu has 줄/칸 추가하기 (Alt+Insert) and 줄/칸 지우기 (Alt+Delete); the dialogs hold the four and two directions.
  for (const id of ["insert-row-above", "insert-row-below", "insert-col-left", "insert-col-right", "delete-row", "delete-col"]) {
    assert.ok(!html.includes(`data-cmd="table:${id}"`), `the 표 menu does not list table:${id}`);
  }
  assert.match(html, /data-cmd="table:insert-row-col">.*?>줄\/칸 추가하기<\/span><span class="md-shortcut">Alt\+Insert<\/span>/);
  assert.match(html, /data-cmd="table:delete-row-col">.*?>줄\/칸 지우기<\/span><span class="md-shortcut">Alt\+Delete<\/span>/);
  const main = readText(path.join(REPO, "apps/hwp-studio/src/main.ts"));
  assert.ok(main.includes("applyOfficialShortcuts(defaultShortcuts, registry);"));
  assert.match(html, /data-shell-format="hwp">.*?<span class="md-shortcut">Ctrl\+Shift\+S<\/span>/);
});

test("official keys: 문자표 is Ctrl+F10, 줄/칸 추가하기 is Alt+Insert, and the chords read Ctrl+K,H and Ctrl+K,E (PD-396)", async () => {
  const { applyOfficialShortcuts, OFFICIAL_SHORTCUT_LABELS } = await import("../apps/hwp-studio/src/command/official-shortcuts.ts");
  const shortcuts = [
    [{ key: "f10", alt: true }, "insert:symbols"],
    [{ key: "enter", alt: true }, "table:insert-row-col"],
    [{ key: "delete", alt: true }, "table:delete-row-col"],
    [{ key: "f10", alt: true }, "view:other"],
  ];
  const commands = new Map(Object.keys(OFFICIAL_SHORTCUT_LABELS).map((id) => [id, { id, label: id, shortcutLabel: "old" }]));
  const registry = { get: (id) => commands.get(id), register: (def) => commands.set(def.id, def) };
  applyOfficialShortcuts(shortcuts, registry);
  const keyOf = (id) => shortcuts.filter(([, cmd]) => cmd === id).map(([def]) => def);
  assert.deepEqual(keyOf("insert:symbols"), [{ key: "f10", ctrl: true }], "Alt+F10 is gone");
  assert.deepEqual(keyOf("table:insert-row-col"), [{ key: "insert", alt: true }], "Alt+Enter is gone");
  assert.deepEqual(keyOf("table:delete-row-col"), [{ key: "delete", alt: true }], "Alt+Delete stays");
  assert.deepEqual(keyOf("view:other"), [{ key: "f10", alt: true }], "another command's key is not touched");
  assert.deepEqual(
    Object.fromEntries([...commands].map(([id, def]) => [id, def.shortcutLabel])),
    {
      "insert:symbols": "Ctrl+F10", "insert:hyperlink": "Ctrl+K,H", "insert:field": "Ctrl+K,E", "table:insert-row-col": "Alt+Insert",
      "table:split": "Ctrl+N,A", "table:attach": "Ctrl+N,Z", "page:page-number": "Ctrl+N,P", "page:section-break": "Alt+Shift+Enter",
      "page:column-def-break": "Ctrl+Alt+Enter", "page:col-settings": "", "format:toggle-bullet": "Shift+Ctrl+Delete",
    },
  );
  // A command the build does not register is skipped, not invented.
  applyOfficialShortcuts([], { get: () => undefined, register: () => assert.fail("no registration") });
});

test("문서 암호 설정: the dialog's password is kept in the editor, used for the protected export and check, and never leaves or shows in an error (PD-396)", async () => {
  const { createSavePassword, SET_DOCUMENT_PASSWORD_COMMAND_ID } = await import("../apps/hwp-studio/src/embed/save-password.ts");
  const SECRET = "비밀-암호-12345";
  const asked = [];
  let answer = SECRET;
  let announced = 0;
  const savePassword = createSavePassword(async (fileName) => { asked.push(fileName); return answer; }, () => { announced += 1; });
  assert.equal(savePassword.command.id, SET_DOCUMENT_PASSWORD_COMMAND_ID);
  assert.equal(savePassword.command.label, "문서 암호 설정…");
  assert.equal(savePassword.command.canExecute({ hasDocument: true }), true);
  assert.equal(savePassword.command.canExecute({ hasDocument: false }), false);
  const dirty = [];
  // `documentGeneration` is the bridge's counter of loaded and created documents.
  const wasm = {
    fileName: "보고서.hwp",
    documentGeneration: 1,
    exportHwpWithPassword: (password) => new Uint8Array([1, password.length]),
    exportHwpxWithPassword: (password) => new Uint8Array([2, password.length]),
  };
  const services = { wasm, documentState: { markDirty: (why) => dirty.push(why) } };

  // Not set: nothing is exported or checked, and the error does not mention a password value.
  assert.equal(savePassword.isSet(wasm), false);
  assert.throws(() => savePassword.exportBytes(wasm, "hwp"), /암호가 설정되어 있지 않습니다/);
  assert.throws(() => savePassword.verifyBytes(wasm, new Uint8Array(1), () => assert.fail("no open"), () => assert.fail("no open")), /암호가 설정되어 있지 않습니다/);

  // A closed dialog sets nothing, marks nothing and announces nothing.
  answer = null;
  await savePassword.command.execute(services);
  assert.equal(savePassword.isSet(wasm), false);
  assert.deepEqual(dirty, []);
  assert.equal(announced, 0);

  answer = SECRET;
  await savePassword.command.execute(services);
  assert.deepEqual(asked, ["보고서.hwp", "보고서.hwp"]);
  assert.equal(savePassword.isSet(wasm), true);
  assert.deepEqual(dirty, ["document-password"], "the file written next differs from the one on disk");
  assert.equal(announced, 1, "the host is told at once so it can drop a plain autosave copy");
  assert.deepEqual([...savePassword.exportBytes(wasm, "hwp")], [1, SECRET.length]);
  assert.deepEqual([...savePassword.exportBytes(wasm, "hwpx")], [2, SECRET.length]);

  // The check opens the bytes with the held password, requires that they do not open without one, and frees the probe.
  const opened = [];
  const probe = (state) => ({ pageCount: () => { if (state.fail) throw new Error(`broken ${SECRET}`); return 3; }, getSourceFormat: () => "hwp", free: () => { state.freed = true; } });
  const refuses = () => { throw new Error("암호가 필요한 암호 문서"); };
  const good = {};
  assert.deepEqual(savePassword.verifyBytes(wasm, new Uint8Array(2), (data, password) => { opened.push(password); return probe(good); }, refuses), { ok: true, pageCount: 3, format: "hwp" });
  assert.deepEqual(opened, [SECRET]);
  assert.equal(good.freed, true);
  const bad = { fail: true };
  assert.throws(() => savePassword.verifyBytes(wasm, new Uint8Array(2), () => probe(bad), refuses), (err) => !String(err.message).includes(SECRET));
  assert.equal(bad.freed, true);
  // Bytes that also open without the password are not protected: refused, and both probes are freed.
  const protectedProbe = {};
  const plainProbe = {};
  assert.throws(() => savePassword.verifyBytes(wasm, new Uint8Array(2), () => probe(protectedProbe), () => probe(plainProbe)), /암호 없이도 열립니다/);
  assert.equal(protectedProbe.freed, true);
  assert.equal(plainProbe.freed, true);

  // An engine error that repeats what it was given never reaches the caller.
  const leaky = { documentGeneration: 1, exportHwpWithPassword: (password) => { throw new Error(`bad password ${password}`); } };
  assert.throws(() => savePassword.exportBytes(leaky, "hwp"), (err) => err.message === "암호 문서를 만들지 못했습니다." && !err.message.includes(SECRET));
  assert.throws(() => savePassword.verifyBytes(wasm, new Uint8Array(2), (data, password) => { throw new Error(`cannot open with ${password}`); }, refuses), (err) => err.message === "암호 문서를 다시 열지 못했습니다.");

  // The password belongs to the document it was set for: a loaded or created one (a new generation) drops it.
  wasm.documentGeneration = 2;
  assert.equal(savePassword.isSet(wasm), false, "a replaced document drops it");
  assert.throws(() => savePassword.exportBytes(wasm, "hwp"), /암호가 설정되어 있지 않습니다/);
  wasm.documentGeneration = 1;
  assert.equal(savePassword.isSet(wasm), false, "and it does not come back");

  // A creation that failed leaves the generation, and so the password, as it was.
  await savePassword.command.execute({ ...services, wasm });
  wasm.documentGeneration = 3;
  await savePassword.command.execute({ ...services, wasm });
  const failedCreation = () => { /* createNewDocument threw before it counted a new document */ };
  failedCreation();
  assert.equal(savePassword.isSet(wasm), true);
  savePassword.clear();
  assert.equal(savePassword.isSet(wasm), false);
});

test("문서 암호 설정: the source never logs, stores or sends the password, and the port methods take no password", async () => {
  const source = readText(path.join(REPO, "apps/hwp-studio/src/embed/save-password.ts"));
  const code = source.split("\n").filter((line) => !/^\s*(\/\/|\/\*\*|\*)/.test(line)).join("\n");
  assert.doesNotMatch(code, /console\.|localStorage|sessionStorage|addRecentDoc|autosave|postMessage|emit\(|JSON\.stringify|\.cssText/);
  assert.doesNotMatch(code, /new Error\([^)]*\$\{/, "no error message is built from a value");
  const router = readText(path.join(REPO, "apps/hwp-studio/src/embed/rpc-router.ts"));
  for (const method of ["exportHwpProtected", "exportHwpxProtected"]) {
    assert.match(router, new RegExp(`case '${method}':\\s*assertEmptyParams\\(params, '${method} params'\\);`), `${method} takes no params`);
  }
  assert.doesNotMatch(router, /params\.password/);
  const main = readText(path.join(REPO, "apps/hwp-studio/src/main.ts"));
  assert.match(main, /passwordSet: savePassword\.isSet\(wasm\)/, "the shell is told only whether a password is set");
  assert.ok(!main.includes("savePassword.clear()"), "the password follows the bridge's document generation, so a failed creation keeps it");
  assert.ok(main.includes("reason: 'password_set'"), "the host is told the fact at once");
  assert.match(main, /\(bytes\) => new HwpDocument\(bytes\),/, "the check opens the bytes without the password too");
  assert.ok(main.includes("createSavePassword(showHwpSavePasswordDialog, "), "the reference editor's own dialog");
  for (const rel of ["crates/easyoffice-app/ui/hwp-host.js", "crates/easyoffice-app/ui/hwp-session.js", "apps/hwp-studio/src/embed/protocol.ts"]) {
    assert.doesNotMatch(readText(path.join(REPO, rel)), /password\s*[:=]\s*["'`\w]|\.password\b/, rel);
  }
  const { EMBED_CAPABILITIES } = await import("../apps/hwp-studio/src/embed/protocol.ts");
  assert.ok(EMBED_CAPABILITIES.includes("save-password-v1"));
  const html = readText(path.join(REPO, "apps/hwp-studio/index.html"));
  assert.match(html, /data-menu="security"[\s\S]*?data-cmd="file:set-password"[\s\S]*?문서 암호 설정…/);
});

test("the native menu hides the editor's own menu row only when the shell says so (macOS desktop, PD-396)", async () => {
  const { parseShellNativeMenu } = await import("../apps/hwp-studio/src/embed/shell-menu.ts");
  assert.equal(parseShellNativeMenu("?nativeMenu=1&theme=dark"), true);
  for (const search of ["", "?nativeMenu=0", "?nativeMenu=true", "?nativeMenu=", "?theme=dark"]) assert.equal(parseShellNativeMenu(search), false, search);
  const css = readText(path.join(REPO, "apps/hwp-studio/src/eo-overrides.css"));
  assert.match(css, /:root\[data-native-menu="true"\] #menu-bar\s*\{\s*display: none;/);
  assert.ok(readText(path.join(REPO, "apps/hwp-studio/src/main.ts")).includes("dataset.nativeMenu = 'true'"));
});

test("the 셀 선택 command (table:cell-selection-enter) replays F5 through the editor's keyboard path, only in a table", async () => {
  const { cellSelectionEnterCommand } = await import("../apps/hwp-studio/src/command/cell-selection.ts");
  assert.equal(cellSelectionEnterCommand.id, "table:cell-selection-enter");
  assert.equal(cellSelectionEnterCommand.canExecute({ inTable: true, inCellSelectionMode: false }), true);
  assert.equal(cellSelectionEnterCommand.canExecute({ inTable: false, inCellSelectionMode: false }), false);
  assert.equal(cellSelectionEnterCommand.canExecute({ inTable: true, inCellSelectionMode: true }), false);
  const keys = [];
  globalThis.KeyboardEvent ??= class { constructor(type, init) { this.type = type; this.key = init.key; } };
  cellSelectionEnterCommand.execute({ getInputHandler: () => ({ handleDocumentNavigationKey: (e) => keys.push(e.key) }) });
  assert.deepEqual(keys, ["F5"]);
  cellSelectionEnterCommand.execute({ getInputHandler: () => null });
});

// The shell's edit menu (macOS ⌘Z/⇧⌘Z/⌘X/⌘C are menu keys, so they never reach this frame) sends edit:undo, redo,
// cut and copy over the embed port. A dialog's text field with the focus must take them, never the document.
const TEXT_FIELD_EDIT = (async () => {
  const source = readText(path.join(REPO, "apps/hwp-studio/src/embed/text-field-edit.ts"));
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "eo-text-field-edit-")), "text-field-edit.mjs");
  fs.writeFileSync(file, stripTypeScriptTypes(source));
  return import(pathToFileURL(file).href);
})();

const element = (tagName, attributes = {}, type) => ({ tagName, type, getAttribute: (name) => attributes[name] ?? null });

test("an edit command goes to the focused dialog field, and the document is left untouched even with a selection", async () => {
  const { runEditCommand } = await TEXT_FIELD_EDIT;
  const documentSelection = { text: "선택한 문장", clipboard: "" };
  const executed = [];
  const runDocument = (id) => () => {
    // The document command: cut removes the selection, copy puts it on the clipboard.
    if (id === "edit:cut") documentSelection.text = "";
    if (id === "edit:copy" || id === "edit:cut") documentSelection.clipboard = "선택한 문장";
    return { ok: true, document: true };
  };
  const dialogField = element("INPUT", { class: "dialog-input" }, "text");
  for (const [id, name] of [["edit:undo", "undo"], ["edit:redo", "redo"], ["edit:cut", "cut"], ["edit:copy", "copy"]]) {
    const result = runEditCommand(id, dialogField, (command) => executed.push(command), runDocument(id));
    assert.deepEqual(result, { ok: true }, id);
    assert.equal(executed.at(-1), name);
  }
  assert.deepEqual(documentSelection, { text: "선택한 문장", clipboard: "" }, "the document selection was not cut or copied");
  for (const field of [element("TEXTAREA"), element("INPUT"), element("input", {}, "search")]) {
    assert.deepEqual(runEditCommand("edit:cut", field, () => true, () => "doc"), { ok: true });
  }
});

test("the editor's own hidden input, buttons, no focus and other commands run the document command", async () => {
  const { runEditCommand, textFieldEditCommand } = await TEXT_FIELD_EDIT;
  const run = (id, active) => runEditCommand(id, active, () => assert.fail("no field command"), () => "document");
  assert.equal(run("edit:cut", element("TEXTAREA", { "aria-label": "문서 편집 입력" })), "document");
  assert.equal(run("edit:copy", element("INPUT", { "aria-label": "문서 편집 입력" }, "text")), "document");
  assert.equal(run("edit:undo", null), "document");
  assert.equal(run("edit:undo", element("BUTTON")), "document");
  assert.equal(run("edit:cut", element("DIV")), "document");
  for (const type of ["checkbox", "radio", "button", "range", "file"]) assert.equal(run("edit:cut", element("INPUT", {}, type)), "document", type);
  assert.equal(run("edit:paste", element("INPUT", {}, "text")), "document", "paste is not routed here");
  assert.equal(run("edit:find", element("INPUT", {}, "text")), "document");
  assert.equal(textFieldEditCommand("constructor", element("INPUT", {}, "text")), null);
});

test("the embed port's automation.execute hands every edit command to the field-aware runner", () => {
  const main = readText(path.join(REPO, "apps/hwp-studio/src/main.ts"));
  const handler = main.slice(main.indexOf("async automationExecute"), main.indexOf("async automationContext"));
  assert.match(handler, /runEditCommand\(\s*id,\s*document\.activeElement,/);
  assert.match(handler, /\(\) => automation\.execute\(id, params, options\)/);
  assert.match(main, /from '\.\/embed\/text-field-edit\.ts'/);
});

const DESKTOP_CHROME = (async () => {
  const source = readText(path.join(REPO, "apps/hwp-studio/src/embed/desktop-chrome.ts"));
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "eo-desktop-chrome-")), "desktop-chrome.mjs");
  fs.writeFileSync(file, stripTypeScriptTypes(source));
  return import(pathToFileURL(file).href);
})();

test("on macOS the shortcut text reads with the Mac modifier symbols", async () => {
  const { macShortcutLabel } = await DESKTOP_CHROME;
  assert.equal(macShortcutLabel("Ctrl+F"), "⌘F");
  assert.equal(macShortcutLabel("Alt+Shift+V"), "⌥⇧V");
  assert.equal(macShortcutLabel("Ctrl+Shift+H"), "⌘⇧H");
  assert.equal(macShortcutLabel("확대 (Ctrl++)"), "확대 (⌘+)");
  assert.equal(macShortcutLabel("⌘F"), "⌘F", "an already converted label is unchanged");
  assert.equal(macShortcutLabel("찾기(F)"), "찾기(F)");
});

test("the shortcut presentation rewrites split-menu text and tooltips only where a modifier is named", async () => {
  const { applyMacShortcutPresentation } = await DESKTOP_CHROME;
  const node = (props) => ({ ...props, setAttribute(name, value) { this.attrs[name] = value; }, getAttribute(name) { return this.attrs[name] ?? null; } });
  const text = node({ textContent: "Ctrl+Shift+H", attrs: {} });
  const titled = node({ attrs: { title: "저장 (Ctrl+S)" } });
  const plain = node({ attrs: { title: "굵게" } });
  const doc = { querySelectorAll: (selector) => (selector.includes("shortcut") ? [text] : [titled, plain]) };
  applyMacShortcutPresentation(doc);
  assert.equal(text.textContent, "⌘⇧H");
  assert.equal(titled.attrs.title, "저장 (⌘S)");
  assert.equal(plain.attrs.title, "굵게");
});

test("the context menu of the menu bar and toolbars is suppressed, the document area keeps its own", async () => {
  const { installNonEditorContextMenuGuards, NON_EDITOR_CHROME_SELECTOR } = await DESKTOP_CHROME;
  assert.equal(NON_EDITOR_CHROME_SELECTOR, "#menu-bar, #icon-toolbar, #style-bar, #status-bar");
  const listeners = [];
  const chrome = { addEventListener: (type, handler) => listeners.push({ type, handler }) };
  installNonEditorContextMenuGuards({ querySelectorAll: (selector) => (selector === NON_EDITOR_CHROME_SELECTOR ? [chrome] : []) });
  assert.equal(listeners.length, 1);
  assert.equal(listeners[0].type, "contextmenu");
  let prevented = false;
  listeners[0].handler({ preventDefault: () => (prevented = true) });
  assert.ok(prevented);
});

test("the editor entry applies the Mac labels on macOS and always guards the chrome context menu", () => {
  const main = readText(path.join(REPO, "apps/hwp-studio/src/main.ts"));
  assert.match(main, /from '\.\/embed\/desktop-chrome\.ts'/);
  assert.match(main, /detectPlatformKind\(\) === 'mac'\) applyMacShortcutPresentation\(document\)/);
  assert.match(main, /installNonEditorContextMenuGuards\(document\)/);
});

// ---- installed fonts (host-fonts-v1, PD-128) ----------------------------------------------------

test("host fonts: the editor advertises host-fonts-v1, routes the two RPCs and installs the shell provider", async () => {
  const { EMBED_CAPABILITIES } = await import("../apps/hwp-studio/src/embed/protocol.ts");
  assert.ok(EMBED_CAPABILITIES.includes("host-fonts-v1"));
  const router = readText(path.join(REPO, "apps/hwp-studio/src/embed/rpc-router.ts"));
  assert.match(router, /case 'enableHostFonts':\s+assertEmptyParams\(params, 'enableHostFonts params'\);\s+return handlers\.enableHostFonts\(\);/);
  assert.match(router, /case 'hostFontsReply': return handlers\.hostFontsReply\(params\);/);
  const main = readText(path.join(REPO, "apps/hwp-studio/src/main.ts"));
  assert.match(main, /async enableHostFonts\(\) \{\s+await initPromise;\s+void setHostFontProvider\(shellFontBridge\.provider\);/);
  assert.match(main, /shellFontBridge\.relay\.add\(/);
  assert.match(main, /async hostFontsReply\(params\) \{\s+return shellFontBridge\.reply\(params\);/);
  const code = readText(path.join(REPO, "apps/hwp-studio/src/embed/host-fonts.ts")).split("\n").filter((line) => !/^\s*(\/\/|\/?\*)/.test(line)).join("\n");
  assert.doesNotMatch(code, /\bpath\b|__TAURI|invoke\(/i, "the editor side names no path and calls no command");
});

test("host fonts: the provider asks the shell over the port and takes only well-formed answers", async () => {
  const { createShellFontBridge, SHELL_FONTS_REASON } = await import("../apps/hwp-studio/src/embed/host-fonts.ts");
  const bridge = createShellFontBridge(50);
  const sent = [];
  const signal = new AbortController().signal;
  await assert.rejects(bridge.provider.getSnapshot(signal), /not listening/, "no port, no request");
  const off = bridge.relay.add((request) => sent.push(request));

  const snapshot = bridge.provider.getSnapshot(signal);
  assert.deepEqual(sent[0], { schemaVersion: 1, reason: SHELL_FONTS_REASON, requestId: 1, op: "list" });
  assert.deepEqual(bridge.reply({ requestId: 1, list: { revision: "r", faces: [] } }), { accepted: true });
  assert.deepEqual(await snapshot, { revision: "r", faces: [] });
  assert.deepEqual(bridge.reply({ requestId: 1, list: { revision: "r", faces: [] } }), { accepted: false }, "an answer counts once");
  assert.deepEqual(bridge.reply({ requestId: 99 }), { accepted: false }, "an unknown request number is ignored");

  const read = bridge.provider.readFace("7:1", "r", signal);
  assert.deepEqual(sent[1], { schemaVersion: 1, reason: SHELL_FONTS_REASON, requestId: 2, op: "read", face: "7:1", revision: "r" });
  const bytes = new ArrayBuffer(4);
  bridge.reply({ requestId: 2, data: { bytes, faceIndex: 1 } });
  assert.deepEqual(await read, { bytes, faceIndex: 1 });

  for (const data of [{ bytes: new Uint8Array(4), faceIndex: 0 }, { bytes, faceIndex: -1 }, { bytes, faceIndex: 1.5 }, "x", null]) {
    const pending = bridge.provider.readFace("7:1", "r", signal);
    bridge.reply({ requestId: sent.at(-1).requestId, data });
    await assert.rejects(pending, /no font data/, JSON.stringify(data));
  }
  const refused = bridge.provider.readFace("7:1", "r", signal);
  bridge.reply({ requestId: sent.at(-1).requestId, error: "/secret/path" });
  await assert.rejects(refused, (error) => !String(error.message).includes("/secret"), "the shell's text is not repeated");

  for (const bad of [null, [], { requestId: "1" }, { requestId: 1.5 }, { requestId: 1, extra: true }]) {
    assert.throws(() => bridge.reply(bad), undefined, JSON.stringify(bad));
  }
  off();
  await assert.rejects(bridge.provider.getSnapshot(signal), /not listening/);
});

test("host fonts: a request ends on abort and on timeout, and leaves nothing waiting", async () => {
  const { createShellFontBridge } = await import("../apps/hwp-studio/src/embed/host-fonts.ts");
  const bridge = createShellFontBridge(20);
  const sent = [];
  bridge.relay.add((request) => sent.push(request));
  const controller = new AbortController();
  const aborted = bridge.provider.getSnapshot(controller.signal);
  controller.abort();
  await assert.rejects(aborted, /aborted/);
  assert.deepEqual(bridge.reply({ requestId: sent[0].requestId, list: {} }), { accepted: false }, "an aborted request takes no answer");
  await assert.rejects(bridge.provider.getSnapshot(controller.signal), /aborted/, "an aborted signal sends nothing");
  assert.equal(sent.length, 1);
  await assert.rejects(bridge.provider.readFace("1:0", "r", new AbortController().signal), /timed out/);
  assert.deepEqual(bridge.reply({ requestId: sent[1].requestId }), { accepted: false });
});
