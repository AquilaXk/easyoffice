import assert from "node:assert/strict";
import test from "node:test";
import { dropSuppressed } from "./drop-suppressed-sarif.mjs";

test("dropSuppressed removes only results with non-empty suppressions", () => {
  const input = {
    version: "2.1.0",
    runs: [
      {
        results: [
          { ruleId: "a", message: { text: "kept" } },
          { ruleId: "b", message: { text: "empty" }, suppressions: [] },
          { ruleId: "c", message: { text: "suppressed" }, suppressions: [{ kind: "inSource" }] },
        ],
      },
    ],
  };
  const { log, dropped } = dropSuppressed(input);
  assert.equal(dropped, 1);
  assert.deepEqual(
    log.runs[0].results.map((r) => r.ruleId),
    ["a", "b"],
  );
  assert.equal(input.runs[0].results.length, 3, "input object is not mutated");
});
