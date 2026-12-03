import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import {
  checkDesktopBundleConfig,
  LINUX_DEB_DEPENDS,
  LINUX_DESKTOP_TEMPLATE,
  LINUX_RPM_DEPENDS,
  LICENSE_FILES,
  NOTICES_FILE,
  PDF_FONT_FILES,
  REQUIRED_ASSOCIATIONS,
  REQUIRED_MIME_TYPES,
  REQUIRED_UTIS,
  bundledContentTypes,
} from "./desktop-file-associations.mjs";

const confUrl = new URL("../crates/easyoffice-desktop/tauri.conf.json", import.meta.url);
const load = () => JSON.parse(fs.readFileSync(confUrl, "utf8"));

test("the committed desktop bundle config satisfies the macOS, Windows and Linux contract", () => {
  assert.deepEqual(checkDesktopBundleConfig(load()), []);
});

test("every required extension is registered under its role", () => {
  const registered = new Map();
  for (const a of load().bundle.fileAssociations) for (const e of a.ext) registered.set(e, a.role);
  for (const [ext, role] of REQUIRED_ASSOCIATIONS) assert.equal(registered.get(ext), role, ext);
});

test("every required extension declares its Linux MIME type", () => {
  const mimeTypes = new Map();
  for (const a of load().bundle.fileAssociations) for (const e of a.ext) mimeTypes.set(e, a.mimeType);
  assert.deepEqual(Object.fromEntries(mimeTypes), Object.fromEntries(REQUIRED_MIME_TYPES));
});

test("the HWP formats declare the exported UTI of this app and the one other software declares", () => {
  const associations = load().bundle.fileAssociations;
  for (const [ext, uti] of REQUIRED_UTIS) {
    const assoc = associations.find((a) => a.ext.includes(ext));
    assert.deepEqual(assoc.contentTypes, [uti.exported], ext);
    const other = associations.find((a) => a.name === uti.externalName);
    assert.deepEqual(other.contentTypes, [uti.external], ext);
    assert.deepEqual(other.ext, [], "the other UTI rides on an association of its own, without an extension");
    assert.equal(other.rank, "Alternate", ext);
    assert.deepEqual(assoc.exportedType, { identifier: uti.exported, conformsTo: uti.conformsTo }, ext);
    assert.equal(assoc.rank, "Alternate", ext);
  }
});

test("the bundler result lists every UTI the Quick Look extensions support", () => {
  // An association with an exported type contributes only that type, so listing a second UTI on it is lost.
  const merged = { ext: ["hwp"], contentTypes: ["a.b", "c.d"], exportedType: { identifier: "a.b" } };
  assert.deepEqual(bundledContentTypes(merged), ["a.b"]);
  const bundled = load().bundle.fileAssociations.flatMap(bundledContentTypes);
  for (const uti of REQUIRED_UTIS.values()) {
    assert.ok(bundled.includes(uti.exported) && bundled.includes(uti.external), uti.exported);
  }
});

test("a missing or mismatched UTI declaration is reported", () => {
  const conf = load();
  const hwp = conf.bundle.fileAssociations.find((a) => a.ext.includes("hwp"));
  const hwpx = conf.bundle.fileAssociations.find((a) => a.ext.includes("hwpx"));
  hwp.contentTypes = [];
  conf.bundle.fileAssociations = conf.bundle.fileAssociations.filter((a) => a.name !== REQUIRED_UTIS.get("hwpx").externalName);
  hwpx.exportedType.conformsTo = ["public.data"];
  const problems = checkDesktopBundleConfig(conf).join("\n");
  assert.match(problems, /'\.hwp' must list contentTypes 'com\.aquilaxk\.easyoffice\.hwp'/);
  assert.match(problems, new RegExp(`'${REQUIRED_UTIS.get("hwpx").externalName}' must list only contentTypes`));
  assert.match(problems, /'com\.aquilaxk\.easyoffice\.hwpx' must conform to public\.data, public\.zip-archive/);
  delete hwp.exportedType;
  assert.match(checkDesktopBundleConfig(conf).join("\n"), /'\.hwp' must export the type/);
});

test("a missing extension, a wrong role or a pushy handler rank is reported", () => {
  const conf = load();
  conf.bundle.fileAssociations = conf.bundle.fileAssociations.filter((a) => !a.ext.includes("hwpx"));
  conf.bundle.fileAssociations.find((a) => a.ext.includes("pdf")).role = "Editor";
  conf.bundle.fileAssociations.find((a) => a.ext.includes("docx")).rank = "Owner";
  const problems = checkDesktopBundleConfig(conf).join("\n");
  assert.match(problems, /'\.hwpx' is missing/);
  assert.match(problems, /'\.pdf' must use role Viewer/);
  assert.match(problems, /rank Alternate/);
});

test("macOS bundle settings are required and a committed signing identity is rejected", () => {
  const conf = load();
  delete conf.bundle.macOS.minimumSystemVersion;
  conf.bundle.macOS.signingIdentity = "Developer ID Application: Someone";
  conf.bundle.targets = ["nsis"];
  conf.bundle.icon = conf.bundle.icon.filter((i) => !i.endsWith(".icns"));
  const problems = checkDesktopBundleConfig(conf).join("\n");
  assert.match(problems, /minimumSystemVersion/);
  assert.match(problems, /signingIdentity must not be committed/);
  assert.match(problems, /targets must include 'app'/);
  assert.match(problems, /icon.icns/);
});

test("Linux packages must declare the WebKitGTK runtime libraries and the bundle targets", () => {
  const conf = load();
  assert.deepEqual(conf.bundle.linux.deb.depends, LINUX_DEB_DEPENDS);
  assert.deepEqual(conf.bundle.linux.rpm.depends, LINUX_RPM_DEPENDS);
  conf.bundle.linux.deb.depends = ["libgtk-3-0"];
  delete conf.bundle.linux.deb.desktopTemplate;
  delete conf.bundle.linux.rpm;
  conf.bundle.targets = ["nsis", "app", "dmg"];
  const problems = checkDesktopBundleConfig(conf).join("\n");
  assert.match(problems, /bundle\.linux\.deb\.depends must list 'libwebkit2gtk-4\.1-0'/);
  assert.match(problems, /bundle\.linux\.rpm\.depends must list 'libxdo\.so\.3\(\)\(64bit\)'/);
  assert.match(problems, /targets must include 'appimage'/);
  assert.match(problems, /bundle\.linux\.deb\.desktopTemplate must be '\.\/linux\/easyoffice\.desktop'/);
  assert.match(problems, /bundle\.linux\.rpm\.desktopTemplate must be/);
  assert.equal(load().bundle.linux.rpm.desktopTemplate, LINUX_DESKTOP_TEMPLATE);
});

test("a missing MIME type on a file association is reported", () => {
  const conf = load();
  delete conf.bundle.fileAssociations.find((a) => a.ext.includes("docx")).mimeType;
  conf.bundle.fileAssociations.find((a) => a.ext.includes("pdf")).mimeType = "text/plain";
  const problems = checkDesktopBundleConfig(conf).join("\n");
  assert.match(problems, /'\.docx' must declare mimeType application\/vnd\.openxmlformats-officedocument\.wordprocessingml\.document/);
  assert.match(problems, /'\.pdf' must declare mimeType application\/pdf/);
});

test("the PDF export font's license must be shipped as a bundle resource, and no second copy of the font", () => {
  const conf = load();
  for (const installed of PDF_FONT_FILES) {
    assert.ok(Object.values(conf.bundle.resources).includes(installed), installed);
  }
  assert.deepEqual(
    Object.values(conf.bundle.resources).filter((installed) => /\.(ttf|otf|woff2?)$/i.test(installed)),
    [],
    "the face comes from the editor's woff2 (PD-397)",
  );
  const key = Object.keys(conf.bundle.resources).find((source) => source.endsWith("NotoSansKR-OFL.txt"));
  delete conf.bundle.resources[key];
  assert.match(checkDesktopBundleConfig(conf).join("\n"), /bundle\.resources must ship 'pdf-fonts\/NotoSansKR-OFL\.txt'/);
});

test("the third-party notice file must be shipped as a bundle resource", () => {
  const conf = load();
  assert.equal(conf.bundle.resources[`../../${NOTICES_FILE}`], NOTICES_FILE);
  delete conf.bundle.resources;
  assert.match(checkDesktopBundleConfig(conf).join("\n"), /bundle\.resources must ship 'THIRD_PARTY_NOTICES\.md'/);
});

test("the license and NOTICE files must be shipped as bundle resources", () => {
  for (const file of LICENSE_FILES) {
    const conf = load();
    assert.equal(conf.bundle.resources[`../../${file}`], file);
    delete conf.bundle.resources[`../../${file}`];
    assert.match(checkDesktopBundleConfig(conf).join("\n"), new RegExp(`bundle\\.resources must ship '${file}'`));
  }
});

test("hwt, hwtx, dotx, ppsx and pages are registered as Editor with Alternate rank and standard MIME types (PD-336)", () => {
  const expected = [
    ["hwt", "Editor", "application/x-hwt"],
    ["hwtx", "Editor", "application/x-hwtx"],
    ["dotx", "Editor", "application/vnd.openxmlformats-officedocument.wordprocessingml.template"],
    ["ppsx", "Editor", "application/vnd.openxmlformats-officedocument.presentationml.slideshow"],
    ["pages", "Editor", "application/x-iwork-pages-sffpages"],
  ];
  const conf = load();
  assert.equal(conf.bundle.macOS.minimumSystemVersion, "11.0");
  for (const [ext, role, mimeType] of expected) {
    assert.equal(REQUIRED_ASSOCIATIONS.get(ext), role, `REQUIRED_ASSOCIATIONS.${ext}`);
    assert.equal(REQUIRED_MIME_TYPES.get(ext), mimeType, `REQUIRED_MIME_TYPES.${ext}`);
    const assoc = conf.bundle.fileAssociations.find((a) => Array.isArray(a.ext) && a.ext.includes(ext));
    assert.ok(assoc, `tauri.conf.json fileAssociations must include .${ext}`);
    assert.equal(assoc.role, role, ext);
    assert.equal(assoc.rank, "Alternate", ext);
    assert.equal(assoc.mimeType, mimeType, ext);
    assert.equal(checkDesktopBundleConfig(conf).length, 0);

    const missing = load();
    missing.bundle.fileAssociations = missing.bundle.fileAssociations.filter((a) => !a.ext.includes(ext));
    assert.match(checkDesktopBundleConfig(missing).join("\n"), new RegExp(`'\\.${ext}' is missing`));

    const badMime = load();
    badMime.bundle.fileAssociations.find((a) => a.ext.includes(ext)).mimeType = "application/octet-stream";
    assert.match(checkDesktopBundleConfig(badMime).join("\n"), new RegExp(`'\\.${ext}' must declare mimeType`));
  }
});
