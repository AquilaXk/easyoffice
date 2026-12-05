import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import test from "node:test";
import { findIntakeViolations } from "./intake-rules.mjs";
import { readText } from "./test-support/read-text.mjs";

const FORMS = [
  ".github/ISSUE_TEMPLATE/bug_report.yml",
  ".github/ISSUE_TEMPLATE/feature_request.yml",
  ".github/ISSUE_TEMPLATE/config.yml",
  ".github/DISCUSSION_TEMPLATE/q-a.yml",
];

test("allows the two issue forms, the config and CONTRIBUTING", () => {
  assert.deepEqual(findIntakeViolations([...FORMS, "CONTRIBUTING.md"]), []);
});

test("requires the bug report, feature request and Q&A discussion forms", () => {
  for (const missing of [FORMS[0], FORMS[1], FORMS[3]]) {
    const problems = findIntakeViolations(FORMS.filter((path) => path !== missing));
    assert.equal(problems.length, 1);
    assert.match(problems[0], /required (issue|discussion) form is missing/);
  }
});

test("rejects other issue forms, pull request templates and label configuration", () => {
  const bad = [
    ".github/ISSUE_TEMPLATE/question.yml",
    ".github/PULL_REQUEST_TEMPLATE.md",
    "docs/pull_request_template.md",
    ".github/PULL_REQUEST_TEMPLATE/default.md",
    ".github/labels.yml",
    ".github/labeler.yaml",
    ".github/ISSUE_TEMPLATE.md",
    ".github/DISCUSSION_TEMPLATE/ideas.yml",
  ];
  assert.equal(findIntakeViolations([...FORMS, ...bad]).length, bad.length);
});

test("the feature request form has the module, problem and duplicate check, and no labels", () => {
  const form = readText(new URL("../.github/ISSUE_TEMPLATE/feature_request.yml", import.meta.url));
  assert.match(form, /^title: "\[기능\] "$/m);
  assert.doesNotMatch(form, /^labels:/m);
  const ids = [...form.matchAll(/^ {4}id: (\S+)$/gm)].map((match) => match[1]);
  assert.deepEqual(ids, ["module", "problem", "solution", "alternatives", "context", "checks"]);
  assert.equal((form.match(/required: true/g) ?? []).length, 4);
});

test("the bug report form keeps the module and required checks, has no labels, and blank issues stay off", () => {
  const form = readText(new URL("../.github/ISSUE_TEMPLATE/bug_report.yml", import.meta.url));
  assert.match(form, /^ {4}id: module$/m);
  assert.doesNotMatch(form, /^labels:/m);
  assert.equal((form.match(/required: true/g) ?? []).length >= 9, true);
  const config = readText(new URL("../.github/ISSUE_TEMPLATE/config.yml", import.meta.url));
  assert.match(config, /^blank_issues_enabled: false$/m);
  assert.match(config, /security\/advisories\/new/);
});

test("the Q&A discussion form asks module, OS, version and question, and config links to the Q&A category", () => {
  const form = readText(new URL("../.github/DISCUSSION_TEMPLATE/q-a.yml", import.meta.url));
  const ids = [...form.matchAll(/^ {4}id: (\S+)$/gm)].map((match) => match[1]);
  assert.deepEqual(ids, ["module", "os", "version", "question"]);
  assert.equal((form.match(/required: true/g) ?? []).length, 4);
  const config = readText(new URL("../.github/ISSUE_TEMPLATE/config.yml", import.meta.url));
  assert.match(config, /discussions\/categories\/q-a/);
});

test("the tracked tree follows the intake rules", () => {
  const tracked = execFileSync("git", ["ls-files"], { encoding: "utf8" }).split("\n").filter(Boolean);
  assert.deepEqual(findIntakeViolations(tracked), []);
});
