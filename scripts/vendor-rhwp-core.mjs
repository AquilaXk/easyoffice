#!/usr/bin/env node
/**
 * Copies a wasm-pack output directory into vendor/rhwp-core/ and rewrites PROVENANCE.json.
 * The WASM is built locally (never in CI) per docs/rhwp-integration-design.md:
 *
 *   cd third_party/rhwp   (sparse checkout from scripts/checkout-rhwp.mjs)
 *   RUSTUP_TOOLCHAIN=<1.93.1 host toolchain> CARGO_TARGET_DIR=<outside the submodule> \
 *     <abs>/wasm-pack build --target web --out-dir <abs outDir> --release
 *   node scripts/vendor-rhwp-core.mjs <outDir> --wasm-pack <abs>/wasm-pack [--host "<description>"]
 *
 * The wasm-pack path is only used to read `--version` and must be an absolute path.
 */

import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { readConfig } from "./verify-rhwp-upstream.mjs";
import { loadRhwpPatches, provenancePatches } from "./rhwp-local-patches.mjs";
import { PROVENANCE_REL, REQUIRED_VENDOR_FILES, VENDOR_DIR_REL, checkVendorCore, describeArtifacts } from "./verify-rhwp-core.mjs";

function parseArgs(argv) {
  const opts = { outDir: null, wasmPack: null, wasmOpt: null, rustflags: null, host: null };
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--wasm-pack" && argv[i + 1]) opts.wasmPack = argv[++i];
    else if (argv[i] === "--wasm-opt" && argv[i + 1]) opts.wasmOpt = argv[++i];
    else if (argv[i] === "--rustflags" && argv[i + 1]) opts.rustflags = argv[++i];
    else if (argv[i] === "--host" && argv[i + 1]) opts.host = argv[++i];
    else if (!argv[i].startsWith("--") && !opts.outDir) opts.outDir = argv[i];
    else throw new Error(`Unknown argument: ${argv[i]}`);
  }
  const absolute = (file) => file && path.isAbsolute(file);
  if (!opts.outDir || !absolute(opts.wasmPack) || !absolute(opts.wasmOpt) || !opts.rustflags) {
    throw new Error("usage: vendor-rhwp-core.mjs <outDir> --wasm-pack <absolute path> --wasm-opt <absolute path> --rustflags <RUSTFLAGS text> [--host <text>]");
  }
  return opts;
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  const root = process.cwd();
  const config = readConfig(root);
  const version = execFileSync(opts.wasmPack, ["--version"], { encoding: "utf8" }).trim().replace(/^wasm-pack\s+/, "");
  if (version !== config.wasmPackVersion) {
    throw new Error(`wasm-pack ${version} differs from config wasmPackVersion ${config.wasmPackVersion}`);
  }
  const target = path.join(root, VENDOR_DIR_REL);
  fs.mkdirSync(target, { recursive: true });
  for (const entry of fs.readdirSync(target)) fs.rmSync(path.join(target, entry), { recursive: true, force: true });
  for (const name of REQUIRED_VENDOR_FILES) fs.copyFileSync(path.join(opts.outDir, name), path.join(target, name));
  const provenance = {
    schemaVersion: 1,
    source: "https://github.com/edwardkim/rhwp",
    version: config.version,
    commit: config.commit,
    rustToolchain: config.rustToolchain,
    wasmPackVersion: config.wasmPackVersion,
    // The wasm-opt wasm-pack downloads and runs on the module (binaryen release number).
    wasmOptVersion: execFileSync(opts.wasmOpt, ["--version"], { encoding: "utf8" }).trim().replace(/^wasm-opt\s+version\s+/, ""),
    // Absolute paths of the build host are mapped away so that the module (panic messages, file names) does not carry them.
    rustflags: opts.rustflags,
    buildCommand: "CARGO_PROFILE_RELEASE_OPT_LEVEL=s RUSTFLAGS=<rustflags> wasm-pack build --target web --release -- --no-default-features --features console_error_panic_hook,wasm-api (cwd: third_party/rhwp)",
    // The local patches (config/rhwp-local-patches.json) that were on the checkout the module was built from.
    localPatches: provenancePatches(loadRhwpPatches(root)),
    buildHost: opts.host ?? `${process.platform}-${process.arch}`,
    artifacts: describeArtifacts(target),
  };
  fs.writeFileSync(path.join(root, PROVENANCE_REL), `${JSON.stringify(provenance, null, 2)}\n`);
  const errors = checkVendorCore(root, config);
  if (errors.length > 0) throw new Error(errors.join("\n"));
  console.log(`vendored ${REQUIRED_VENDOR_FILES.length} files into ${VENDOR_DIR_REL}`);
}

try {
  main();
} catch (err) {
  console.error(err instanceof Error ? err.message : String(err));
  process.exit(1);
}
