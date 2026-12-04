// External intake rules (PD-274, PD-441): issues come in only as bug reports and feature requests. The
// tracked tree may hold the two issue forms, their config and CONTRIBUTING.md; pull request templates,
// other issue forms and label configuration stay forbidden. Discussions (PD-442) get one form, the Q&A
// category template.

const REQUIRED_ISSUE_FORMS = ["bug_report.yml", "feature_request.yml"];
const ALLOWED_ISSUE_TEMPLATE_FILES = new Set([...REQUIRED_ISSUE_FORMS, "config.yml"]);
const ISSUE_TEMPLATE_DIR = ".github/ISSUE_TEMPLATE/";
const DISCUSSION_QA_FORM = ".github/DISCUSSION_TEMPLATE/q-a.yml";
const DISCUSSION_TEMPLATE_DIR = ".github/DISCUSSION_TEMPLATE/";
const FORBIDDEN_NAME = /(^|\/)(pull_request_template(\.[^/]*)?|labeler\.ya?ml|labels\.ya?ml|issue_template\.[^/]*)$/i;
const FORBIDDEN_DIR = /(^|\/)pull_request_template\//i;

/** Problems among tracked paths, one string per path that breaks the intake rules. */
export function findIntakeViolations(paths) {
  const problems = [];
  for (const form of REQUIRED_ISSUE_FORMS) {
    if (!paths.includes(`${ISSUE_TEMPLATE_DIR}${form}`)) {
      problems.push(`${ISSUE_TEMPLATE_DIR}${form}: required issue form is missing`);
    }
  }
  if (!paths.includes(DISCUSSION_QA_FORM)) {
    problems.push(`${DISCUSSION_QA_FORM}: required discussion form is missing`);
  }
  for (const rel of paths) {
    if (rel.startsWith(DISCUSSION_TEMPLATE_DIR) && rel !== DISCUSSION_QA_FORM) {
      problems.push(`${rel}: only q-a.yml may live in ${DISCUSSION_TEMPLATE_DIR}`);
      continue;
    }
    if (rel.startsWith(ISSUE_TEMPLATE_DIR)) {
      if (!ALLOWED_ISSUE_TEMPLATE_FILES.has(rel.slice(ISSUE_TEMPLATE_DIR.length))) {
        problems.push(`${rel}: only bug_report.yml, feature_request.yml and config.yml may live in ${ISSUE_TEMPLATE_DIR}`);
      }
    } else if (FORBIDDEN_NAME.test(rel) || FORBIDDEN_DIR.test(rel)) {
      problems.push(`${rel}: pull request templates and label configuration are not allowed`);
    }
  }
  return problems;
}
