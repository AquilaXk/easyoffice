import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  MAX_SHARDS,
  parseOnlyMode,
  parseShardSpec,
  runSteps,
  selectShardGroups,
} from "./webkit-dom/support.mjs";

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const RUN_SCRIPT = path.join(REPO, "scripts/webkit-dom/run.mjs");

test("parseShardSpec accepts empty/unset and valid 1-based <index>/<total> specs up to MAX_SHARDS", () => {
  assert.equal(MAX_SHARDS, 64);
  assert.equal(parseShardSpec(undefined), null);
  assert.equal(parseShardSpec(null), null);
  assert.equal(parseShardSpec(""), null);
  assert.deepEqual(parseShardSpec("1/1"), { index: 1, total: 1 });
  assert.deepEqual(parseShardSpec("1/4"), { index: 1, total: 4 });
  assert.deepEqual(parseShardSpec("4/4"), { index: 4, total: 4 });
  assert.deepEqual(parseShardSpec(`${MAX_SHARDS}/${MAX_SHARDS}`), { index: MAX_SHARDS, total: MAX_SHARDS });
});

test("parseShardSpec fails closed on out-of-range, malformed, or padded values", () => {
  const invalid = [
    " ",
    " 1/4",
    "1/4 ",
    "1 / 4",
    "0/4",
    "5/4",
    "1/0",
    "0/0",
    "-1/4",
    "+1/4",
    "1/-4",
    "01/4",
    "1/04",
    `1/${MAX_SHARDS + 1}`,
    `${MAX_SHARDS + 1}/${MAX_SHARDS + 1}`,
    "1/999999999999999999999",
    "1",
    "1/2/3",
    "a/b",
    "1.5/4",
    "NaN/4",
    123,
  ];
  for (const raw of invalid) {
    assert.throws(() => parseShardSpec(raw), /EO_SHARD/, `expected rejection for ${JSON.stringify(raw)}`);
  }
});

test("parseOnlyMode accepts unset/empty and zoom, and fails closed on unknown modes", () => {
  assert.equal(parseOnlyMode(undefined), null);
  assert.equal(parseOnlyMode(null), null);
  assert.equal(parseOnlyMode(""), null);
  assert.equal(parseOnlyMode("zoom"), "zoom");
  for (const raw of [" ", "ZOOM", " zoom", "zoom ", "sheet", "all", 42]) {
    assert.throws(() => parseOnlyMode(raw), /EO_ONLY/, `expected rejection for ${JSON.stringify(raw)}`);
  }
});

test("selectShardGroups partitions multi-module steps with global round-robin, zero loss, and zero overlap", () => {
  const noop = async () => {};
  const groups = [
    { module: "SHEET", steps: [["s0", noop], ["s1", noop], ["s2", noop]] },
    { module: "DOC", steps: [["d3", noop], ["d4", noop]] },
    { module: "HWP", steps: [["h5", noop], ["h6", noop], ["h7", noop], ["h8", noop]] },
    { module: "PDF", steps: [["p9", noop]] },
  ];
  const expectedOrder = ["SHEET:s0", "SHEET:s1", "SHEET:s2", "DOC:d3", "DOC:d4", "HWP:h5", "HWP:h6", "HWP:h7", "HWP:h8", "PDF:p9"];

  // Unsharded returns the same groups.
  assert.equal(selectShardGroups(groups, null), groups);

  const seen = new Map();
  const perShardCounts = [];
  for (let index = 1; index <= 4; index += 1) {
    const selected = selectShardGroups(groups, { index, total: 4 });
    // Empty modules must be omitted.
    for (const g of selected) assert.ok(g.steps.length > 0);
    const ids = selected.flatMap((g) => g.steps.map(([name]) => `${g.module}:${name}`));
    perShardCounts.push(ids.length);
    // Relative order inside each shard matches the global order.
    let prevPos = -1;
    for (const id of ids) {
      const pos = expectedOrder.indexOf(id);
      assert.ok(pos > prevPos, `shard ${index} broke step order at ${id}`);
      prevPos = pos;
      assert.equal(seen.has(id), false, `duplicate step ${id} across shards`);
      seen.set(id, index);
    }
  }
  // Exact partition across all 4 shards.
  assert.deepEqual(perShardCounts, [3, 3, 2, 2]);
  assert.equal(seen.size, expectedOrder.length);
  // Global index 3 (DOC:d3) lands on shard 4 (3 % 4 === 3), proving cross-module interleaving.
  assert.equal(seen.get("DOC:d3"), 4);
  assert.equal(seen.get("PDF:p9"), 2);
});

test("selectShardGroups and runSteps fail closed when 0 steps are selected or shard spec is invalid", async () => {
  const noop = async () => {};
  assert.throws(() => selectShardGroups([], null), /no steps/i);
  assert.throws(() => selectShardGroups([{ module: "SHEET", steps: [] }], null), /no steps/i);
  assert.throws(
    () => selectShardGroups([{ module: "SHEET", steps: [["a", noop], ["b", noop]] }], { index: 3, total: 4 }),
    /selected 0 steps/,
  );
  assert.throws(
    () => selectShardGroups([{ module: "SHEET", steps: [["a", noop]] }], { index: 0, total: 4 }),
    /invalid shard/,
  );
  assert.throws(
    () => selectShardGroups([{ module: "SHEET", steps: [["a", noop]] }], { index: 1, total: MAX_SHARDS + 1 }),
    /invalid shard/,
  );

  let launchCalled = false;
  await assert.rejects(
    () =>
      runSteps({
        launch: async () => {
          launchCalled = true;
          throw new Error("should not launch");
        },
        baseUrl: "http://127.0.0.1:1",
        captureDir: path.join(REPO, ".scratch/unused-empty-run-steps"),
        groups: [],
      }),
    /no steps/i,
  );
  assert.equal(launchCalled, false, "runSteps must fail closed before launching browser");
});

test("webkit-dom run.mjs fails closed before browser/engine startup on invalid EO_SHARD, invalid EO_ONLY, or 0-step shard", () => {
  const cases = [
    { env: { EO_SHARD: "5/4" }, pattern: /EO_SHARD/ },
    { env: { EO_SHARD: "01/4" }, pattern: /EO_SHARD/ },
    { env: { EO_ONLY: "bogus" }, pattern: /EO_ONLY/ },
    { env: { EO_ONLY: "zoom", EO_SHARD: "64/64" }, pattern: /selected 0 steps/ },
  ];
  for (const { env, pattern } of cases) {
    assert.throws(
      () =>
        execFileSync(process.execPath, [RUN_SCRIPT], {
          env: { PATH: process.env.PATH || "", ...env },
          encoding: "utf8",
          stdio: "pipe",
        }),
      (err) => {
        assert.notEqual(err.status, 0);
        const combined = `${err.stdout || ""}\n${err.stderr || ""}`;
        assert.match(combined, pattern, `expected ${pattern} in output for ${JSON.stringify(env)}, got:\n${combined}`);
        return true;
      },
    );
  }
});
