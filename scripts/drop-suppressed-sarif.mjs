#!/usr/bin/env node
// Usage: node scripts/drop-suppressed-sarif.mjs <report.sarif>
// Removes results carrying a non-empty `suppressions` array (such as reviewed `nosemgrep` lines)
// from a SARIF file in place so uploaded reports contain only unsuppressed findings.
import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

export function dropSuppressed(log) {
  let dropped = 0;
  const runs = Array.isArray(log?.runs)
    ? log.runs.map((run) => {
        if (!run || !Array.isArray(run.results)) return run;
        const results = run.results.filter((result) => {
          const suppressed =
            Array.isArray(result?.suppressions) &&
            result.suppressions.some((s) => s && typeof s === "object" && !Array.isArray(s) && s.status !== "rejected");
          if (suppressed) dropped += 1;
          return !suppressed;
        });
        return { ...run, results };
      })
    : [];
  const base = log && typeof log === "object" && !Array.isArray(log) ? log : {};
  return { log: { ...base, runs }, dropped };
}

function main(argv) {
  const [sarifPath, ...rest] = argv;
  if (!sarifPath || rest.length > 0) {
    console.error("usage: drop-suppressed-sarif.mjs <report.sarif>");
    return 2;
  }
  const { log, dropped } = dropSuppressed(JSON.parse(readFileSync(sarifPath, "utf8")));
  writeFileSync(sarifPath, JSON.stringify(log));
  const kept = log.runs.reduce((sum, run) => sum + (run?.results?.length ?? 0), 0);
  console.log(`${sarifPath}: dropped ${dropped} suppressed result(s), kept ${kept}`);
  return 0;
}

const invokedPath = process.argv[1] ? pathToFileURL(resolve(process.argv[1])).href : "";
if (invokedPath === import.meta.url) process.exitCode = main(process.argv.slice(2));
