/**
 * Override manifest for the hwp-studio overlay (PD-081).
 *
 * config/rhwp-studio-overrides.json lists every overlay file that replaces or extends an upstream
 * rhwp-studio file (the reference app's studio-host pattern). This module validates the manifest, keeps it in
 * sync with apps/hwp-studio/src, and pins the upstream baseline: each counterpart records the
 * SHA-256 of the upstream file the override was written against (line endings normalised), so an
 * rhwp bump that changes a forked file fails until the override is reviewed.
 * Node built-in modules only.
 */

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

export const MANIFEST_REL = "config/rhwp-studio-overrides.json";
export const OVERLAY_REL = "apps/hwp-studio";
export const UPSTREAM_STUDIO_REL = "third_party/rhwp/rhwp-studio";
const STRATEGIES = new Set(["extension", "fork", "contribution"]);
const SHA256_RE = /^[0-9a-f]{64}$/;
/** Overlay source files that are not upstream overrides. */
const OVERLAY_NON_OVERRIDE = new Set([
  "src/eo-overrides.css",
  "src/style.css",
  "src/vite-env.d.ts",
  // EasyOffice-only module (no upstream counterpart): shell shortcut forwarding over the embed port.
  "src/embed/shell-shortcuts.ts",
  // EasyOffice-only modules split out of main.ts: global shortcuts, file input and drop, open pipeline,
  // status-bar zoom controls, toolbar wiring and the contextual toolbar groups.
  "src/embed/global-shortcuts.ts",
  "src/embed/file-drop.ts",
  "src/embed/open-pipeline.ts",
  "src/embed/password-open.ts",
  "src/ui/zoom-controls.ts",
  "src/ui/toolbar-wiring.ts",
  "src/ui/context-toolbar-groups.ts",
  // EasyOffice-only module: the 파일 menu as shell commands, shell theme and recent documents.
  "src/embed/shell-menu.ts",
  // EasyOffice-only module: page batches for the shell's print path (getPrintPages RPC).
  "src/embed/print-batch.ts",
  // EasyOffice-only module: bounded paragraph range read and single-snapshot batch edits for Copilot (copilot-v1).
  "src/embed/copilot-bridge.ts",
  // EasyOffice-only module: the installed fonts as the editor's host-font provider, asked over the embed port (PD-128).
  "src/embed/host-fonts.ts",
  // EasyOffice-only module (참조 앱 port): the 보기 menu toggle for the toolbar labels.
  "src/ui/toolbar-labels.ts",
  // EasyOffice-only module (참조 앱 menu event id): the 표 menu's 셀 선택 command.
  "src/command/cell-selection.ts",
  // EasyOffice-only module: the keys and key labels of the official 한글 menu pages (PD-396).
  "src/command/official-shortcuts.ts",
  // EasyOffice-only modules: 쪽 번호 매기기 (dialog over the engine's setPageNumberPosition) and 구역 나누기 (splitSection) (PD-403).
  "src/command/page-number.ts",
  "src/command/page-number-model.ts",
  "src/command/section-break.ts",
  "src/command/convert-editable.ts",
  "src/styles/page-number.css",
  // EasyOffice-only modules (PD-447): 날짜/시간 문자열·코드·형식 (the local rhwp patch insertDateField), 개요 번호 모양
  // (createNumbering and setSectionDef), 정렬 (the local rhwp patch permuteParagraphs) and the 눈금자 check items.
  "src/command/date-time.ts",
  "src/command/date-time-model.ts",
  "src/command/outline.ts",
  "src/command/outline-model.ts",
  "src/command/sort.ts",
  // EasyOffice-only modules (PD-452): 파일 이름 넣기 (the local rhwp patch insertFileNameField), 글자 겹치기 (the engine's insertCharOverlap),
  // 개요 적용/해제 (the editor's applyStyle) and 편집 > 글자 바꾸기 (대문자/소문자, 전각/반각, 일어: replaceText over the block).
  "src/command/file-name.ts",
  "src/command/overlap.ts",
  "src/command/overlap-model.ts",
  "src/command/outline-toggle.ts",
  "src/command/outline-toggle-model.ts",
  "src/command/char-convert.ts",
  "src/command/char-convert-model.ts",
  "src/command/sort-model.ts",
  "src/ui/rulers.ts",
  // EasyOffice-only module (the reference editor's save-password dialog and WASM export): 보안 ▸ 문서 암호 설정 (PD-396).
  "src/embed/save-password.ts",
  // EasyOffice-only modules (PD-459): 보안 ▸ 문서 암호 변경 및 해제 (the dialog over the password the editor holds) and 쪽 ▸ 다단 설정 나누기
  // (the local rhwp patch insertColumnDefBreak).
  "src/embed/password-change-dialog.ts",
  "src/command/column-break.ts",
  // EasyOffice-only module: the shell's edit commands go to a focused dialog text field, never the document.
  "src/embed/text-field-edit.ts",
  // EasyOffice-only module (참조 앱 port): macOS shortcut labels and the chrome context-menu guard.
  "src/embed/desktop-chrome.ts",
  // EasyOffice-only modules (참조 앱 port): cut deletes a text selection only after the clipboard accepted it.
  "src/command/clipboard-cut.ts",
  "src/command/safe-cut.ts",
  // EasyOffice-only modules (참조 앱 port): custom select combo boxes, color picker palette, font authoring policy, font-set dialog rules and popup coordinator.
  "src/core/font-authoring-policy.ts",
  // EasyOffice-only module: the nine static Pretendard catalog names served by the one variable file (PD-298).
  "src/core/pretendard-variable.ts",
  "src/ui/toolbar-popup.ts",
  "src/ui/custom-select.ts",
  "src/ui/color-picker.ts",
  "src/styles/custom-select.css",
  "src/styles/color-picker.css",
  "src/styles/font-set-dialog.css",
]);

/** SHA-256 of upstream text with CRLF normalised to LF (the baseline the manifest pins). */
export function normalizedSha256Text(text) {
  return crypto.createHash("sha256").update(text.replaceAll("\r\n", "\n")).digest("hex");
}

export function normalizedSha256(file) {
  return normalizedSha256Text(fs.readFileSync(file, "utf8"));
}

export function readManifest(root) {
  return JSON.parse(fs.readFileSync(path.join(root, MANIFEST_REL), "utf8"));
}

function isSafeRelative(value) {
  if (typeof value !== "string" || value.length === 0) return false;
  const segments = value.split(/[\\/]+/);
  return !path.isAbsolute(value) && !/^[A-Za-z]:/.test(value) && !segments.includes("..");
}

function checkEntries(manifest) {
  const errors = [];
  const seen = new Set();
  const lists = [
    ["overrides", "id"],
    ["assetOverrides", "path"],
  ];
  for (const [listName, key] of lists) {
    if (!Array.isArray(manifest[listName])) {
      errors.push(`${MANIFEST_REL}: ${listName} must be an array`);
      continue;
    }
    for (const entry of manifest[listName]) {
      const id = entry?.[key];
      if (!isSafeRelative(id) || seen.has(`${listName}:${id}`)) errors.push(`${MANIFEST_REL}: invalid or duplicate ${listName} ${key} '${id}'`);
      seen.add(`${listName}:${id}`);
      if (!STRATEGIES.has(entry?.strategy)) errors.push(`${MANIFEST_REL}: ${listName} '${id}' has an invalid strategy`);
      if (typeof entry?.reason !== "string" || entry.reason.trim() === "") errors.push(`${MANIFEST_REL}: ${listName} '${id}' needs a reason`);
    }
  }
  return errors;
}

function listOverlaySources(root) {
  const base = path.join(root, OVERLAY_REL, "src");
  const found = [];
  const walk = (dir) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else found.push(path.relative(path.join(root, OVERLAY_REL), full).split(path.sep).join("/"));
    }
  };
  if (fs.existsSync(base)) walk(base);
  return found;
}

/** Structural checks: every override has an overlay file and every overlay source is listed. */
export function checkManifestStructure(root, manifest) {
  const errors = [];
  if (manifest.schemaVersion !== 1) errors.push(`${MANIFEST_REL}: schemaVersion must be 1`);
  errors.push(...checkEntries(manifest));
  if (errors.length > 0) return errors;
  const listed = new Set();
  for (const { id } of manifest.overrides) {
    const rel = `src/${id}.ts`;
    listed.add(rel);
    if (!fs.existsSync(path.join(root, OVERLAY_REL, rel))) errors.push(`${MANIFEST_REL}: override '${id}' has no overlay file ${OVERLAY_REL}/${rel}`);
  }
  for (const { path: assetPath } of manifest.assetOverrides) {
    if (!fs.existsSync(path.join(root, OVERLAY_REL, assetPath))) {
      errors.push(`${MANIFEST_REL}: asset override '${assetPath}' has no overlay file`);
    }
  }
  for (const rel of listOverlaySources(root)) {
    if (!listed.has(rel) && !OVERLAY_NON_OVERRIDE.has(rel)) errors.push(`${OVERLAY_REL}/${rel} is not listed in ${MANIFEST_REL}`);
  }
  return errors;
}

/** Path of a baseline entry inside rhwp-studio (counterparts live under src/, assets keep their path). */
export function studioFileRel(kind, id) {
  return kind === "overrides" ? `src/${id}.ts` : id;
}

function upstreamPathFor(kind, id) {
  return path.join(UPSTREAM_STUDIO_REL, studioFileRel(kind, id));
}

function checkUpstreamTables(manifest, config) {
  const errors = [];
  const upstream = manifest.upstream ?? {};
  if (upstream.commit !== config.commit || upstream.version !== config.version) {
    errors.push(`${MANIFEST_REL}: upstream commit/version differ from config/rhwp-upstream.json`);
  }
  const counterparts = upstream.counterparts ?? {};
  const assets = upstream.assets ?? {};
  errors.push(...checkUpstreamTableEntries(counterparts, assets), ...checkUpstreamCoverage(manifest, counterparts, assets));
  return errors;
}

function checkUpstreamTableEntries(counterparts, assets) {
  const errors = [];
  for (const [name, table] of [
    ["counterparts", counterparts],
    ["assets", assets],
  ]) {
    for (const [id, sha] of Object.entries(table)) {
      if (!SHA256_RE.test(String(sha))) errors.push(`${MANIFEST_REL}: upstream.${name}['${id}'] must be a SHA-256`);
      if (!isSafeRelative(id)) errors.push(`${MANIFEST_REL}: upstream.${name} has an unsafe path '${id}'`);
    }
  }
  return errors;
}

function checkUpstreamCoverage(manifest, counterparts, assets) {
  const errors = [];
  for (const { id } of manifest.overrides) {
    if (!(id in counterparts)) errors.push(`${MANIFEST_REL}: upstream.counterparts is missing '${id}'`);
  }
  for (const { path: assetPath, upstream: source } of manifest.assetOverrides) {
    if (!(source in assets)) errors.push(`${MANIFEST_REL}: upstream.assets is missing '${source}' (for ${assetPath})`);
  }
  for (const source of manifest.verbatimAssets ?? []) {
    if (!(source in assets)) errors.push(`${MANIFEST_REL}: upstream.assets is missing verbatim asset '${source}'`);
  }
  return errors;
}

function checkUpstreamFiles(root, counterparts, assets) {
  const errors = [];
  const checks = [
    ...Object.entries(counterparts).map(([id, sha]) => [upstreamPathFor("overrides", id), sha]),
    ...Object.entries(assets).map(([id, sha]) => [upstreamPathFor("assets", id), sha]),
  ];
  for (const [rel, sha] of checks) {
    const file = path.join(root, rel);
    const shown = rel.split(path.sep).join("/");
    if (!fs.existsSync(file)) errors.push(`upstream file ${shown} is missing`);
    else if (normalizedSha256(file) !== sha) {
      errors.push(`upstream ${shown} changed since its override was written (review ${MANIFEST_REL})`);
    }
  }
  return errors;
}

/** Baseline checks against the sparse upstream checkout (skipped when it is not present). */
export function checkUpstreamBaseline(root, manifest, config) {
  const errors = checkUpstreamTables(manifest, config);
  if (errors.length > 0) return errors;
  if (!fs.existsSync(path.join(root, config.path, ".git"))) return errors;
  const upstream = manifest.upstream ?? {};
  return checkUpstreamFiles(root, upstream.counterparts ?? {}, upstream.assets ?? {});
}

export function verifyOverrides(root, config) {
  let manifest;
  try {
    manifest = readManifest(root);
  } catch (err) {
    return [`${MANIFEST_REL} cannot be read: ${err.message}`];
  }
  const errors = checkManifestStructure(root, manifest);
  if (errors.length > 0) return errors;
  return checkUpstreamBaseline(root, manifest, config);
}
