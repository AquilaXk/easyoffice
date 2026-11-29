/**
 * Local patches on top of the pinned rhwp checkout (PD-403), kept the way the svg2pdf patches are (PD-101):
 * every patched file is recorded with the git blob id of the upstream file the patch was made against (`base`) and
 * of the patched result (`patched`), and the patches themselves are plain unified diffs in `patches/rhwp/`.
 *
 *  - `scripts/checkout-rhwp.mjs` resets the patched files to the pinned commit and applies the diffs in order,
 *  - `scripts/verify-rhwp-upstream.mjs` accepts a modified work tree only when the modified files are the recorded
 *    ones and their blob ids are the recorded `patched` ids,
 *  - `scripts/update-rhwp.mjs` refuses a new pin when rhwp changed a patched file (the patch must be merged by hand and
 *    the record updated) and says so before anything is written; an untouched file is patched again by the checkout,
 *  - `vendor/rhwp-core/PROVENANCE.json` records which patches the WebAssembly module was built with.
 *
 * Node built-in modules only.
 */

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";

/** Git blob object id of `data` (the same as scripts/rhwp-svg2pdf.mjs; not imported, that module needs the verifier). */
export function blobOid(data) {
  const head = Buffer.from(`blob ${data.length}\0`);
  return crypto.createHash("sha1").update(head).update(data).digest("hex");
}

export const RHWP_PATCHES_REL = "config/rhwp-local-patches.json";
const SAFE_REL = /^[A-Za-z0-9_./-]+$/;
const OID = /^[0-9a-f]{40}$/;

/** `{ file: { base, patched, patches: [{ id, file, summary }] } }` as a Map; empty when there is no record. */
export function loadRhwpPatches(root) {
  const file = path.join(root, RHWP_PATCHES_REL);
  if (!fs.existsSync(file)) return new Map();
  return new Map(Object.entries(JSON.parse(fs.readFileSync(file, "utf8")).files ?? {}));
}

/** Structural problems of the record (unsafe paths, bad ids, missing diffs). */
export function checkRhwpPatchRecord(root, patches) {
  const errors = [];
  for (const [rel, record] of patches) {
    if (!SAFE_REL.test(rel) || rel.includes("..")) errors.push(`${RHWP_PATCHES_REL}: unsafe path '${rel}'`);
    if (!OID.test(String(record?.base)) || !OID.test(String(record?.patched)) || record.base === record.patched) {
      errors.push(`${RHWP_PATCHES_REL}: ${rel} needs two different 40-digit blob ids (base, patched)`);
    }
    if (!Array.isArray(record?.patches) || record.patches.length === 0) errors.push(`${RHWP_PATCHES_REL}: ${rel} lists no patch`);
    for (const patch of record?.patches ?? []) {
      if (!SAFE_REL.test(String(patch?.file)) || String(patch.file).includes("..") || !patch.file.startsWith("patches/rhwp/")) {
        errors.push(`${RHWP_PATCHES_REL}: ${rel} patch '${patch?.file}' must be a file under patches/rhwp/`);
      } else if (!fs.existsSync(path.join(root, patch.file))) {
        errors.push(`${RHWP_PATCHES_REL}: ${rel} patch '${patch.file}' is missing`);
      }
      if (typeof patch?.id !== "string" || typeof patch?.summary !== "string" || patch.summary.trim() === "") {
        errors.push(`${RHWP_PATCHES_REL}: ${rel} patch '${patch?.file}' needs an id and a summary`);
      }
    }
  }
  return errors;
}

/** Blob ids are recorded over LF bytes, so no line-end conversion (Windows `core.autocrlf=true`) may touch the work tree. */
export const LF_GIT_CONFIG = ["-c", "core.autocrlf=false", "-c", "core.eol=lf"];

function git(cwd, args, input) {
  return execFileSync("git", [...LF_GIT_CONFIG, ...args], { cwd, encoding: "utf8", input, stdio: [input === undefined ? "ignore" : "pipe", "pipe", "pipe"] });
}

const blobOf = (dir, rel) => (fs.existsSync(path.join(dir, rel)) ? blobOid(fs.readFileSync(path.join(dir, rel))) : null);

/** Puts every patched file back to the pinned commit's version (the work tree is a clone of rhwp, not of this repository). */
export function resetPatchedFiles(dir, patches) {
  for (const rel of patches.keys()) {
    if (blobOf(dir, rel) !== null) git(dir, ["checkout", "-q", "--", rel]);
  }
}

/** Applies the recorded diffs to a work tree whose patched files are at their upstream version; checks the result. */
export function applyRhwpPatches(root, dir, patches) {
  for (const [rel, record] of patches) {
    const before = blobOf(dir, rel);
    if (before === record.patched) continue;
    if (before !== record.base) {
      throw new Error(`${rel} is neither the version the patches were made against (${record.base.slice(0, 10)}) nor the patched one; it is ${String(before).slice(0, 10)}`);
    }
    for (const patch of record.patches) {
      // A Windows checkout may have turned the diff into CRLF; `git apply` rejects that, so feed it LF-only on stdin.
      const diff = fs.readFileSync(path.resolve(root, patch.file), "utf8").replace(/\r\n/g, "\n");
      git(dir, ["apply", "--whitespace=nowarn"], diff);
    }
    const after = blobOf(dir, rel);
    if (after !== record.patched) {
      throw new Error(`${rel} after its patches is ${String(after).slice(0, 10)}, the record says ${record.patched.slice(0, 10)}; update ${RHWP_PATCHES_REL}`);
    }
  }
}

/**
 * Judges the lines of `git status --porcelain` of the rhwp work tree: a modified file is allowed only when it is a
 * recorded one with its recorded `patched` blob. Returns the problems (empty when the tree is clean or patched as recorded).
 */
export function checkPatchedTree(dir, patches, porcelainLines) {
  const errors = [];
  for (const line of porcelainLines) {
    // "XY path": the status may have lost its leading blank to a trim of the whole output.
    const [, status = "", rel = ""] = /^\s*(\S+)\s+(.*)$/.exec(line) ?? [];
    const record = patches.get(rel);
    if (!record || status !== "M") {
      errors.push(`${line.trim()} (not a recorded local patch)`);
    } else if (blobOf(dir, rel) !== record.patched) {
      errors.push(`${rel} differs from the recorded patched version ${record.patched.slice(0, 10)} (run node scripts/checkout-rhwp.mjs)`);
    }
  }
  return errors;
}

/**
 * Update plan check: rhwp's own version of each patched file at the new commit must still be the one the patches were
 * made against. A changed file is a conflict: merge the patch by hand and update the record.
 */
export function planRhwpPatches({ root, remote, url, commit }) {
  const problems = [];
  for (const [rel, record] of loadRhwpPatches(root)) {
    let upstream;
    try {
      upstream = remote.readBlobAt(url, commit, rel);
    } catch {
      problems.push(`${rel} carries local patches (${record.patches.map((p) => p.id).join(", ")}) but is missing at the new rhwp commit; remove or move the patch and update ${RHWP_PATCHES_REL}`);
      continue;
    }
    const id = blobOid(upstream);
    if (id !== record.base) {
      problems.push(
        `${rel} carries local patches (${record.patches.map((p) => p.id).join(", ")}) but rhwp changed it (${record.base.slice(0, 10)} -> ${id.slice(0, 10)}); `
          + `merge the patches by hand (or drop them when rhwp made the same change) and update ${RHWP_PATCHES_REL}`,
      );
    }
  }
  return problems;
}

/** What the vendored module's PROVENANCE.json records of the patches it was built with. */
export function provenancePatches(patches) {
  return [...patches].map(([file, record]) => ({ file, patched: record.patched, patches: record.patches.map((p) => p.id) }));
}
