import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { dropSuppressed } from "./drop-suppressed-sarif.mjs";

test("dropSuppressed removes only results with active non-rejected suppressions", () => {
  const input = {
    version: "2.1.0",
    runs: [
      {
        results: [
          { ruleId: "a", message: { text: "kept" } },
          { ruleId: "b", message: { text: "empty" }, suppressions: [] },
          { ruleId: "c", message: { text: "suppressed" }, suppressions: [{ kind: "inSource" }] },
          { ruleId: "d", message: { text: "rejected" }, suppressions: [{ kind: "external", status: "rejected" }] },
          { ruleId: "e", message: { text: "null+rejected" }, suppressions: [null, { kind: "external", status: "rejected" }] },
          { ruleId: "f", message: { text: "accepted" }, suppressions: [{ kind: "external", status: "accepted" }] },
          {
            ruleId: "g",
            message: { text: "rejected+accepted" },
            suppressions: [{ kind: "external", status: "rejected" }, { kind: "external", status: "accepted" }],
          },
          { ruleId: "h", message: { text: "underReview" }, suppressions: [{ kind: "external", status: "underReview" }] },
          { ruleId: "i", message: { text: "primitive-entries" }, suppressions: ["bad", 1, true, []] },
        ],
      },
    ],
  };
  const { log, dropped } = dropSuppressed(input);
  assert.equal(dropped, 4);
  assert.deepEqual(
    log.runs[0].results.map((r) => r.ruleId),
    ["a", "b", "d", "e", "i"],
  );
  assert.equal(input.runs[0].results.length, 9, "input object is not mutated");
});

test("dropSuppressed handles missing or non-array runs safely", () => {
  for (const input of [{}, { version: "2.1.0", runs: null }, { version: "2.1.0", runs: "bad" }, null]) {
    const { log, dropped } = dropSuppressed(input);
    assert.equal(dropped, 0);
    assert.deepEqual(log.runs, []);
  }
});

test("drop-suppressed-sarif CLI rewrites SARIF in place when invoked by relative path", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "eo-sarif-"));
  const sarif = path.join(dir, "report.sarif");
  const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  try {
    fs.writeFileSync(
      sarif,
      JSON.stringify({
        version: "2.1.0",
        runs: [{ results: [{ ruleId: "keep" }, { ruleId: "drop", suppressions: [{ kind: "inSource" }] }] }],
      }),
    );
    const res = spawnSync(process.execPath, ["./scripts/drop-suppressed-sarif.mjs", sarif], {
      cwd: repoRoot,
      encoding: "utf8",
    });
    assert.equal(res.status, 0, res.stderr);
    const updated = JSON.parse(fs.readFileSync(sarif, "utf8"));
    assert.deepEqual(
      updated.runs[0].results.map((r) => r.ruleId),
      ["keep"],
    );
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
