#!/usr/bin/env node
/**
 * Vendored page script guard (PD-405): crates/easyoffice-app/ui/vendor/<name>/ holds a third-party browser build exactly as
 * its package published it. It is not hand-written source (the content scans skip it), so it is pinned another way: each
 * directory has a PROVENANCE.json that names the version, the MIT-compatible license and the size and SHA-256 of every
 * file it lists, and the license text sits next to the script.
 *
 * Fails closed when a file differs in size or SHA-256, a listed file is missing, a file is not listed, the license is not on
 * the allowed list, or the license text is missing.
 */

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

export const VENDOR_DIR_REL = "crates/easyoffice-app/ui/vendor";
const ALLOWED_LICENSES = new Set(["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "Zlib", "ISC"]);
const SHA256_RE = /^[0-9a-f]{64}$/;
const SAFE_SEGMENT_RE = /^[A-Za-z0-9_.-]+$/;

function isSafeRelativeFile(rel) {
  if (typeof rel !== "string" || rel === "") return false;
  const parts = rel.split("/");
  return parts.every((seg) => SAFE_SEGMENT_RE.test(seg) && seg !== "." && seg !== "..");
}

function walkFiles(baseDir, relPrefix, out, errors, name) {
  for (const entry of fs.readdirSync(baseDir, { withFileTypes: true })) {
    const rel = relPrefix ? `${relPrefix}/${entry.name}` : entry.name;
    const full = path.join(baseDir, entry.name);
    if (entry.isSymbolicLink()) {
      errors.push(`${name}: ${rel} must not be a symlink`);
    } else if (entry.isDirectory()) {
      walkFiles(full, rel, out, errors, name);
    } else if (entry.isFile()) {
      out.push(rel);
    }
  }
}

/**
 * Font files under an OFL directory carry the copyright notice and the license text with every copy (OFL 1.1 condition 2):
 * `fontLicense: "OFL-1.1"` in PROVENANCE.json needs `fonts/OFL.txt` with the license heading and a copyright line, and a
 * directory that ships `.woff2` files must declare it.
 */
function checkFontLicense(dir, name, provenance, actualFiles) {
  const hasFonts = actualFiles.some((file) => file.endsWith(".woff2"));
  if (provenance.fontLicense === undefined) return hasFonts ? [`${name}: .woff2 files need "fontLicense": "OFL-1.1" and fonts/OFL.txt`] : [];
  if (provenance.fontLicense !== "OFL-1.1") return [`${name}: fontLicense ${JSON.stringify(provenance.fontLicense)} is not an allowed one`];
  const file = path.join(dir, "fonts", "OFL.txt");
  if (!fs.existsSync(file) || !fs.statSync(file).isFile()) return [`${name}: fonts/OFL.txt is missing`];
  const text = fs.readFileSync(file, "utf8");
  return /^Copyright \(c\) .+/m.test(text) && text.includes("SIL OPEN FONT LICENSE Version 1.1")
    ? []
    : [`${name}: fonts/OFL.txt needs a copyright line and the OFL 1.1 text`];
}

function checkOne(dir, name) {
  const errors = [];
  const provenancePath = path.join(dir, "PROVENANCE.json");
  if (!fs.existsSync(provenancePath)) return [`${name}: PROVENANCE.json is missing`];
  let provenance;
  try {
    provenance = JSON.parse(fs.readFileSync(provenancePath, "utf8"));
  } catch (err) {
    return [`${name}: PROVENANCE.json is not JSON (${err.message})`];
  }
  if (!ALLOWED_LICENSES.has(provenance.license)) errors.push(`${name}: license ${JSON.stringify(provenance.license)} is not an allowed one`);
  if (provenance.name !== name) errors.push(`${name}: PROVENANCE.json names ${JSON.stringify(provenance.name)}`);
  if (typeof provenance.version !== "string" || provenance.version === "") errors.push(`${name}: version is required`);
  if (provenance.unmodified !== true) errors.push(`${name}: the file must be the published one (unmodified: true)`);
  const listed = Object.entries(provenance.files ?? {});
  for (const [file, entry] of listed) {
    if (!isSafeRelativeFile(file)) {
      errors.push(`${name}: unsafe file name ${JSON.stringify(file)}`);
      continue;
    }
    const full = path.join(dir, ...file.split("/"));
    if (!fs.existsSync(full) || fs.lstatSync(full).isSymbolicLink() || !fs.statSync(full).isFile()) {
      errors.push(`${name}: ${file} is listed but missing`);
      continue;
    }
    if (entry.sha256 === undefined && entry.bytes === undefined) continue;
    const bytes = fs.readFileSync(full);
    if (!SHA256_RE.test(String(entry.sha256))) errors.push(`${name}: ${file} needs a sha256`);
    else if (crypto.createHash("sha256").update(bytes).digest("hex") !== entry.sha256) errors.push(`${name}: ${file} differs from the pinned SHA-256`);
    if (bytes.length !== entry.bytes) errors.push(`${name}: ${file} is ${bytes.length} bytes, pinned ${entry.bytes}`);
  }
  const actualFiles = [];
  walkFiles(dir, "", actualFiles, errors, name);
  for (const file of actualFiles) {
    if (file !== "PROVENANCE.json" && !Object.hasOwn(provenance.files ?? {}, file)) errors.push(`${name}: ${file} is not listed in PROVENANCE.json`);
  }
  const license = path.join(dir, "LICENSE.txt");
  if (!fs.existsSync(license) || fs.statSync(license).size === 0) errors.push(`${name}: LICENSE.txt is missing`);
  errors.push(...checkFontLicense(dir, name, provenance, actualFiles));
  return errors;
}

/** Problems of the vendored page scripts under `root`, one string each (none when the directory does not exist). */
export function checkUiVendor(root) {
  const base = path.join(root, VENDOR_DIR_REL);
  if (!fs.existsSync(base)) return [];
  return fs
    .readdirSync(base, { withFileTypes: true })
    .flatMap((entry) => (entry.isDirectory() ? checkOne(path.join(base, entry.name), entry.name) : [`${entry.name}: only directories belong in ${VENDOR_DIR_REL}`]));
}
