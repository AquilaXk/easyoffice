import assert from "node:assert/strict";
import test from "node:test";
import { cargoCacheKey, neutralCargoLock, neutralCargoManifest } from "./cargo-cache-key.mjs";

test("neutralCargoManifest blanks only [workspace.package] version", () => {
  const v1 = '[workspace]\nmembers = ["a"]\n\n[workspace.package]\nversion = "0.3.0"\nedition = "2021"\n';
  const v2 = '[workspace]\nmembers = ["a"]\n\n[workspace.package]\nversion = "0.4.0"\nedition = "2021"\n';
  const dep = '[workspace]\nmembers = ["a"]\n\n[workspace.dependencies]\nserde = "1.0"\n\n[workspace.package]\nversion = "0.3.0"\n';
  assert.equal(neutralCargoManifest(v1), neutralCargoManifest(v2));
  assert.notEqual(neutralCargoManifest(v1), neutralCargoManifest(dep));
  const noPkgVersionA = '[workspace.package]\nedition = "2021"\n\n[package]\nname = "a"\nversion = "1.0.0"\n';
  const noPkgVersionB = '[workspace.package]\nedition = "2021"\n\n[package]\nname = "a"\nversion = "2.0.0"\n';
  assert.notEqual(
    neutralCargoManifest(noPkgVersionA),
    neutralCargoManifest(noPkgVersionB),
    "neutralCargoManifest never crosses into a following TOML section when [workspace.package] omits version",
  );
});

test("neutralCargoLock blanks workspace crate versions while keeping external dependency versions", () => {
  const lockA = [
    "[[package]]",
    'name = "easyoffice-app"',
    'version = "0.3.0"',
    'dependencies = ["serde"]',
    "",
    "[[package]]",
    'name = "serde"',
    'version = "1.0.210"',
    'source = "registry+https://github.com/rust-lang/crates.io-index"',
    "",
  ].join("\n");
  const lockB = lockA.replace('version = "0.3.0"', 'version = "0.4.0"');
  const lockDepBump = lockA.replace('version = "1.0.210"', 'version = "1.0.211"');
  assert.equal(neutralCargoLock(lockA), neutralCargoLock(lockB));
  assert.notEqual(neutralCargoLock(lockA), neutralCargoLock(lockDepBump));
  assert.equal(
    cargoCacheKey([{ name: "Cargo.lock", text: lockA }]),
    cargoCacheKey([{ name: "Cargo.lock", text: lockB }]),
  );
  assert.notEqual(
    cargoCacheKey([{ name: "Cargo.lock", text: lockA }]),
    cargoCacheKey([{ name: "Cargo.lock", text: lockDepBump }]),
  );
});
