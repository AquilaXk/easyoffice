import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { readText } from "./test-support/read-text.mjs";

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function listYamlFiles(dirRel) {
  const full = path.join(REPO, dirRel);
  if (!fs.existsSync(full)) return [];
  const results = [];
  for (const entry of fs.readdirSync(full, { withFileTypes: true })) {
    const rel = path.posix.join(dirRel, entry.name);
    if (entry.isDirectory()) {
      const actionFile = path.posix.join(rel, "action.yml");
      if (fs.existsSync(path.join(REPO, actionFile))) results.push(actionFile);
    } else if (entry.isFile() && (entry.name.endsWith(".yml") || entry.name.endsWith(".yaml"))) {
      results.push(rel);
    }
  }
  return results.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
}

const workflows = listYamlFiles(".github/workflows");
const actions = listYamlFiles(".github/actions");
const allCiYaml = [...workflows, ...actions];

const REPO_PATH_RE =
  /(?<![A-Za-z0-9_./-])((?:scripts|\.github\/(?:workflows|actions)|apps\/[A-Za-z0-9_-]+|crates\/[A-Za-z0-9_-]+)\/[A-Za-z0-9_./@-]+\.(?:mjs|sh|ps1|json|yml|yaml|toml|rs))(?![A-Za-z0-9_/-])/g;

test("every external GitHub Action is pinned to a 40-char commit SHA with a version comment", () => {
  assert.ok(workflows.length >= 2);
  for (const rel of allCiYaml) {
    const lines = readText(path.join(REPO, rel)).split("\n");
    for (let i = 0; i < lines.length; i += 1) {
      const match = lines[i].match(/^\s*(?:-\s*)?uses:\s*(.+?)\s*$/);
      if (!match) continue;
      const target = match[1];
      if (target.startsWith("./")) {
        const localAction = path.join(REPO, target.slice(2), "action.yml");
        assert.ok(fs.existsSync(localAction), `${rel}:${i + 1} local action '${target}' is missing action.yml`);
      } else {
        assert.match(
          target,
          /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+(?:\/[A-Za-z0-9_.-]+)*@[0-9a-f]{40}\s+#\s+v\S+/,
          `${rel}:${i + 1} action '${target}' must be pinned to a 40-char hex SHA with a # v... comment`,
        );
      }
    }
  }
});

test("every workflow declares top-level permissions and job timeouts", () => {
  for (const rel of workflows) {
    const text = readText(path.join(REPO, rel));
    assert.match(text, /^permissions:\s*$/m, `${rel} must declare explicit permissions`);
    const jobsIndex = text.indexOf("\njobs:\n");
    assert.ok(jobsIndex >= 0, `${rel} must define top-level jobs:`);
    const jobsSection = text.slice(jobsIndex + 1);
    const jobs = jobsSection.split(/\n(?= {2}[a-z][\w-]*:\s*(?:#.*)?\n)/).slice(1);
    assert.ok(jobs.length >= 1, `${rel} has no jobs`);
    for (const job of jobs) {
      const jobName = job.match(/^ {2}([\w-]+):/)[1];
      assert.match(job, /^\s{4}timeout-minutes:\s+\d+/m, `${rel} job '${jobName}' must set timeout-minutes`);
    }
  }
});

function extractStepBlock(lines, lineIndex) {
  let start = lineIndex;
  while (start > 0 && !/^\s*-\s+/.test(lines[start])) {
    start -= 1;
  }
  const baseIndent = lines[start].search(/\S/);
  let end = start + 1;
  while (end < lines.length) {
    const line = lines[end];
    if (line.trim() !== "") {
      const indent = line.search(/\S/);
      if (indent < baseIndent || (/^\s*-\s+/.test(line) && indent <= baseIndent)) break;
    }
    end += 1;
  }
  return lines.slice(start, end).join("\n");
}

test("every actions/checkout step sets persist-credentials: false within its own step", () => {
  for (const rel of allCiYaml) {
    const lines = readText(path.join(REPO, rel)).split("\n");
    for (let i = 0; i < lines.length; i += 1) {
      if (!lines[i].includes("actions/checkout@")) continue;
      const stepBlock = extractStepBlock(lines, i);
      assert.match(
        stepBlock,
        /persist-credentials:\s*false/,
        `${rel}:${i + 1} actions/checkout must set persist-credentials: false`,
      );
    }
  }
});

test("all workflow and composite-action caches keep pull_request runs read-only", () => {
  let rustCacheCount = 0;
  let cacheSaveStepCount = 0;
  for (const rel of allCiYaml) {
    const lines = readText(path.join(REPO, rel)).split("\n");
    for (let i = 0; i < lines.length; i += 1) {
      const line = lines[i];
      if (line.includes("Swatinem/rust-cache@")) {
        rustCacheCount += 1;
        const stepBlock = extractStepBlock(lines, i);
        assert.match(
          stepBlock,
          /save-if:\s*\$\{\{\s*github\.event_name\s*!=\s*'pull_request'\s*\}\}/,
          `${rel}:${i + 1} Swatinem/rust-cache must set save-if to keep pull_request runs read-only`,
        );
      } else if (/uses:\s*actions\/cache(?:\/save)?@/.test(line) && !line.includes("actions/cache/restore@")) {
        cacheSaveStepCount += 1;
        const stepBlock = extractStepBlock(lines, i);
        assert.match(
          stepBlock,
          /^\s+if:\s*.*github\.event_name\s*!=\s*'pull_request'/m,
          `${rel}:${i + 1} actions/cache save step must exclude pull_request runs`,
        );
      } else if (line.includes("actions/setup-node@") && rel !== ".github/actions/setup-node-ci/action.yml") {
        const stepBlock = extractStepBlock(lines, i);
        assert.doesNotMatch(
          stepBlock,
          /^\s+cache:/m,
          `${rel}:${i + 1} must use ./.github/actions/setup-node-ci rather than actions/setup-node built-in cache`,
        );
      }
    }
  }
  assert.ok(rustCacheCount >= 6, `expected >= 6 Swatinem/rust-cache steps, found ${rustCacheCount}`);
  assert.ok(cacheSaveStepCount >= 4, `expected >= 4 guarded cache write steps, found ${cacheSaveStepCount}`);
});

test("workflow job dependency and release-guard trigger contracts hold", () => {
  const ci = readText(path.join(REPO, ".github/workflows/ci.yml"));
  const ciJobs = ci.slice(ci.indexOf("\njobs:\n") + 1).split(/\n(?= {2}[a-z][\w-]*:\s*(?:#.*)?\n)/).slice(1);
  for (const job of ciJobs) {
    const name = job.match(/^ {2}([\w-]+):/)[1];
    if (name === "sonar") {
      assert.match(job, /^\s{4}needs:\s*\[checks,\s*checks-rust,\s*node-tests\]/m, "ci.yml sonar must wait on checks, checks-rust and node-tests");
    } else {
      assert.doesNotMatch(job, /^\s{4}needs:/m, `ci.yml job '${name}' must run in parallel without needs:`);
    }
  }

  const latestGuard = readText(path.join(REPO, ".github/workflows/latest-guard.yml"));
  assert.match(
    latestGuard,
    /on:\s*\n\s+release:\s*\n\s+types:\s*\[published,\s*edited,\s*released\]/,
    "latest-guard.yml must trigger on release published, edited, and released",
  );

  const release = readText(path.join(REPO, ".github/workflows/release.yml"));
  const releaseJobs = release.slice(release.indexOf("\njobs:\n") + 1).split(/\n(?= {2}[a-z][\w-]*:\s*(?:#.*)?\n)/).slice(1);
  assert.equal(releaseJobs.length, 6, "release.yml must define the 6 release jobs");
  for (const job of releaseJobs) {
    const jobName = job.match(/^ {2}([\w-]+):/)[1];
    assert.match(
      job,
      /uses:\s*\.\/\.github\/actions\/assert-sha[\s\S]*?expected-sha:\s*\$\{\{\s*github\.sha\s*\}\}/,
      `release.yml job '${jobName}' must verify checked-out commit via ./.github/actions/assert-sha`,
    );
    const checkoutIdx = job.indexOf("actions/checkout@");
    const assertShaIdx = job.indexOf("./.github/actions/assert-sha");
    assert.ok(
      checkoutIdx >= 0 && assertShaIdx > checkoutIdx,
      `release.yml job '${jobName}' must run ./.github/actions/assert-sha after actions/checkout`,
    );
  }

  const timingsBlock = release.slice(release.indexOf("\n  release-timings:"));
  assert.match(
    timingsBlock,
    /^\s{4}if:\s*always\(\)\s*&&\s*!cancelled\(\)\s*&&\s*needs\.release-macos\.result\s*!=\s*'skipped'/m,
    "release.yml release-timings must guard against cancelled runs and skipped tag pushes",
  );
});

test("all literal repo paths, working directories, --prefix dirs, and hashFiles lockfiles exist", () => {
  for (const rel of allCiYaml) {
    const text = readText(path.join(REPO, rel));
    for (const match of text.matchAll(REPO_PATH_RE)) {
      const targetRel = match[1];
      if (/[$*{}]/.test(targetRel) || /\/(target|dist)\//.test(targetRel)) continue;
      assert.ok(fs.existsSync(path.join(REPO, targetRel)), `${rel} references missing path '${targetRel}'`);
    }
    for (const match of text.matchAll(/^\s+working-directory:\s*([A-Za-z0-9_./-]+)\s*$/gm)) {
      const dirRel = match[1];
      assert.ok(fs.existsSync(path.join(REPO, dirRel)), `${rel} references missing working-directory '${dirRel}'`);
    }
    for (const match of text.matchAll(/--prefix\s+([A-Za-z0-9_./-]+)/g)) {
      const prefixRel = match[1];
      assert.ok(fs.existsSync(path.join(REPO, prefixRel)), `${rel} references missing --prefix '${prefixRel}'`);
    }
    for (const match of text.matchAll(/hashFiles\(([^)]+)\)/g)) {
      for (const pathMatch of match[1].matchAll(/['"]([^'"]+)['"]/g)) {
        const lockRel = pathMatch[1];
        if (lockRel.includes("*")) continue;
        assert.ok(fs.existsSync(path.join(REPO, lockRel)), `${rel} hashFiles references missing file '${lockRel}'`);
      }
    }
  }
});

test("workflow and job-level env blocks do not reference step-only contexts (runner or steps)", () => {
  for (const rel of workflows) {
    const lines = readText(path.join(REPO, rel)).split("\n");
    let scope = "top";
    let envIndent = -1;
    for (let i = 0; i < lines.length; i += 1) {
      const line = lines[i];
      if (line.trim() === "" || line.trim().startsWith("#")) continue;
      const indent = line.search(/\S/);
      if (indent === 0 && line.startsWith("jobs:")) {
        scope = "jobs";
        envIndent = -1;
        continue;
      }
      if (envIndent >= 0 && indent <= envIndent) {
        envIndent = -1;
      }
      if (envIndent >= 0) {
        assert.doesNotMatch(
          line,
          /\$\{\{[^}]*\b(?:runner|steps)\./,
          `${rel}:${i + 1} workflow/job env must not reference step-only context`,
        );
        continue;
      }
      if ((scope === "top" && indent === 0 && /^env:\s*$/.test(line)) || (scope === "jobs" && indent === 4 && /^ {4}env:\s*$/.test(line))) {
        envIndent = indent;
      }
    }
  }
});

test("the Node suites run as shards of the whole test glob and reach sonar as one report (PD-370)", () => {
  const ci = readText(path.join(REPO, ".github/workflows/ci.yml"));
  const jobs = ci.slice(ci.indexOf("\njobs:\n") + 1).split(/\n(?= {2}[a-z][\w-]*:\s*(?:#.*)?\n)/).slice(1);
  const jobText = (name) => jobs.find((job) => job.startsWith(`  ${name}:`));
  const nodeTests = jobText("node-tests");
  assert.ok(nodeTests, "ci.yml defines node-tests");

  const matrix = nodeTests.match(/^\s{8}shard:\s*\[([\d,\s]+)\]/m);
  assert.ok(matrix, "node-tests lists its shard numbers");
  const shards = matrix[1].split(",").map((n) => Number(n.trim()));
  const count = shards.length;
  assert.ok(count >= 2, "the suites are split");
  assert.deepEqual(shards, Array.from({ length: count }, (_, i) => i + 1), "the shards are numbered 1..n");
  assert.match(nodeTests, /^\s{6}fail-fast:\s*false/m, "one failing shard does not hide the result of the others");

  // The shard and its total, the lcov file and the artifact name all follow the matrix value.
  assert.match(nodeTests, new RegExp(`--test-shard=\\$\\{\\{ matrix\\.shard \\}\\}/${count}\\b`), "the total of --test-shard is the matrix size");
  assert.match(nodeTests, /name: node-tests \(\$\{\{ matrix\.shard \}\}\/\d+\)/);
  assert.ok(nodeTests.includes(`name: node-tests (\${{ matrix.shard }}/${count})`), "the job name shows the total");
  assert.match(nodeTests, /--test-reporter=lcov --test-reporter-destination=coverage\/js-\$\{\{ matrix\.shard \}\}\.lcov/);
  assert.match(nodeTests, /name: js-coverage-lcov-\$\{\{ matrix\.shard \}\}\n\s+path: coverage\/js-\$\{\{ matrix\.shard \}\}\.lcov/);
  assert.match(nodeTests, /"scripts\/test-\*\.mjs"/, "every test file is offered to the sharding");

  // The job that merges reads one file per shard and nothing else.
  const sonar = jobText("sonar");
  const merge = sonar.match(/node scripts\/merge-lcov\.mjs coverage\/js\.lcov((?: coverage\/js-\d+\.lcov)+)/);
  assert.ok(merge, "sonar merges the shard reports into coverage/js.lcov");
  assert.deepEqual(
    merge[1].trim().split(" "),
    shards.map((n) => `coverage/js-${n}.lcov`),
    "sonar merges exactly the reports of the shards",
  );
  assert.match(sonar, /pattern:\s*js-coverage-lcov-\*\n\s+merge-multiple:\s*true/);
  assert.match(readText(path.join(REPO, "sonar-project.properties")), /^sonar\.javascript\.lcov\.reportPaths=coverage\/js\.lcov$/m);

  // The limit stays at least 1.5 times the expected shard time (about 8 min, PD-370).
  const limit = Number(nodeTests.match(/^\s{4}timeout-minutes:\s+(\d+)/m)[1]);
  assert.ok(limit >= 1.5 * 8 && limit <= 30, `node-tests timeout ${limit}m`);
});

test("webkit-dom runs as balanced shards with distinct failure capture artifacts (PD-469)", () => {
  const ci = readText(path.join(REPO, ".github/workflows/ci.yml"));
  const jobs = ci.slice(ci.indexOf("\njobs:\n") + 1).split(/\n(?= {2}[a-z][\w-]*:\s*(?:#.*)?\n)/).slice(1);
  const jobText = (name) => jobs.find((job) => job.startsWith(`  ${name}:`));
  const webkitDom = jobText("webkit-dom");
  assert.ok(webkitDom, "ci.yml defines webkit-dom");

  const matrix = webkitDom.match(/^\s{8}shard:\s*\[([\d,\s]+)\]/m);
  assert.ok(matrix, "webkit-dom lists its shard numbers");
  const shards = matrix[1].split(",").map((n) => Number(n.trim()));
  const count = shards.length;
  assert.ok(count >= 2, "webkit-dom is split into multiple shards");
  assert.deepEqual(shards, Array.from({ length: count }, (_, i) => i + 1), "webkit-dom shards are numbered 1..n");
  assert.match(webkitDom, /^\s{6}fail-fast:\s*false/m, "one failing webkit-dom shard does not cancel sibling shards");

  assert.ok(webkitDom.includes(`name: webkit-dom (\${{ matrix.shard }}/${count})`), "webkit-dom job name shows shard/total");
  assert.match(
    webkitDom,
    new RegExp(`EO_SHARD:\\s*\\$\\{\\{\\s*matrix\\.shard\\s*\\}\\}/${count}\\b`),
    "webkit-dom passes EO_SHARD matching matrix size",
  );
  assert.match(
    webkitDom,
    /name:\s*webkit-dom-captures-\$\{\{\s*matrix\.shard\s*\}\}/,
    "webkit-dom failure capture artifacts include shard number to avoid collisions",
  );
  assert.match(
    webkitDom,
    /if:\s*steps\.webkit-cache\.outputs\.cache-hit != 'true' && github\.event_name != 'pull_request' && matrix\.shard == 1/,
    "only shard 1 saves Playwright/WebKit cache on miss to avoid concurrent upload races",
  );

  const limit = Number(webkitDom.match(/^\s{4}timeout-minutes:\s+(\d+)/m)[1]);
  assert.ok(limit >= 30 && limit <= 50, `webkit-dom shard timeout ${limit}m must stay bounded well under 60m`);

  const webkitLinux = jobText("webkit-dom-linux");
  assert.ok(webkitLinux, "ci.yml defines webkit-dom-linux");
  assert.match(webkitLinux, /^\s+EO_ONLY:\s*zoom\s*$/m, "webkit-dom-linux keeps EO_ONLY: zoom");
  assert.doesNotMatch(webkitLinux, /\bEO_SHARD\b/, "webkit-dom-linux runs the small zoom subset without sharding");
});

test("macOS verify splits Quick Look checks into verify-quicklook and keeps release LTO intact (PD-466)", () => {
  const ci = readText(path.join(REPO, ".github/workflows/ci.yml"));
  const jobs = ci.slice(ci.indexOf("\njobs:\n") + 1).split(/\n(?= {2}[a-z][\w-]*:\s*(?:#.*)?\n)/).slice(1);
  const jobText = (name) => jobs.find((job) => job.startsWith(`  ${name}:`));
  const verify = jobText("verify");
  const verifyQl = jobText("verify-quicklook");
  assert.ok(verify && verifyQl, "ci.yml defines both verify and verify-quicklook");
  assert.doesNotMatch(verify, /run-quicklook-tests\.mjs/, "verify offloads Quick Look crate checks to verify-quicklook");
  assert.match(verifyQl, /run-quicklook-tests\.mjs/, "verify-quicklook runs Quick Look crate checks");
  assert.match(verifyQl, /build-quicklook-macos\.mjs --universal/, "verify-quicklook verifies universal Quick Look slices");
  assert.match(
    verifyQl.slice(0, verifyQl.indexOf("steps:")),
    /CARGO_PROFILE_RELEASE_LTO:\s*"off"[\s\S]*CARGO_PROFILE_RELEASE_CODEGEN_UNITS:\s*"16"/,
    "verify-quicklook shares release profile flags at job level so universal build reuses test artifacts (PD-262, PD-466)",
  );
  assert.match(verify, /build-quicklook-macos\.mjs --arch arm64/, "verify builds only the host-architecture Quick Look slice");
  assert.match(verify, /CARGO_PROFILE_RELEASE_LTO:\s*"off"/, "CI verify disables thin LTO to avoid runner timeouts");

  const release = readText(path.join(REPO, ".github/workflows/release.yml"));
  assert.doesNotMatch(release, /CARGO_PROFILE_RELEASE_LTO/, "release.yml keeps full Cargo.toml release LTO");
  assert.match(release, /CARGO_PROFILE_DEV_DEBUG:\s*"0"/, "release.yml disables dev debuginfo for faster gate tests");
  assert.match(release, /CARGO_PROFILE_TEST_DEBUG:\s*"0"/, "release.yml disables test debuginfo for faster gate tests");

  const apt = readText(path.join(REPO, ".github/actions/install-linux-deps/action.yml"));
  assert.match(apt, /\/etc\/apt\/apt\.conf\.d\/80-ci-network/, "install-linux-deps persists apt retry and timeout config");
  assert.match(apt, /timeout -k 10 \d+ apt-get update/, "install-linux-deps bounds apt-get update with timeout");
  assert.match(apt, /timeout -k 10 \d+ apt-get install/, "install-linux-deps bounds apt-get install with timeout");

  const security = readText(path.join(REPO, ".github/workflows/security.yml"));
  assert.match(security, /node scripts\/drop-suppressed-sarif\.mjs semgrep\.sarif/, "security.yml strips reviewed suppressions from Semgrep SARIF");

  assert.doesNotMatch(
    ci,
    /echo\s+"key=\$\(node scripts\/cargo-cache-key\.mjs/,
    "ci.yml must not embed cargo-cache-key.mjs inside echo (masks non-zero exit codes)",
  );
  const keyMatches = [...ci.matchAll(/id:\s*cargo-key[\s\S]*?echo "key=\$key" >> "\$GITHUB_OUTPUT"/g)];
  assert.equal(keyMatches.length, 2, "ci.yml has two guarded cargo-key resolution steps");
  for (const [block] of keyMatches) {
    assert.match(block, /set -euo pipefail/);
    assert.match(block, /key="\$\(node scripts\/cargo-cache-key\.mjs [^)]+\)"/);
    assert.match(block, /test -n "\$key"/);
  }
});
