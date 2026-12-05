import test from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { loadUiModule } from "./test-support/load-ui-module.mjs";

// The sources of the citations (PD-457): the list the document keeps is cleaned to the engine's bounds, an author text becomes people,
// and each style writes a citation and an entry of the bibliography.

const ui = (name) => fileURLToPath(new URL("../crates/easyoffice-app/ui/" + name, import.meta.url));
const env = {};
loadUiModule(ui("doc-cite-model.js"), env);
loadUiModule(ui("doc-cite-format.js"), env);
const M = env.__EASYOFFICE_DOC_CITE_MODEL__;
const F = env.__EASYOFFICE_DOC_CITE_FORMAT__;

const plain = (text) => text.replaceAll(F.ITALIC_ON, "").replaceAll(F.ITALIC_OFF, "");
const person = (last, first = "", middle = "") => ({ last, first, middle });
const book = {
  tag: "Smi20", type: "Book", authors: [person("Smith", "John", "Quincy")],
  fields: { Title: "Deep Work", Year: "2020", City: "Seoul", Publisher: "Hanbit", Edition: "2nd" },
};
const article = {
  tag: "Doe19", type: "JournalArticle", authors: [person("Doe", "Jane"), person("Roe", "Richard")],
  fields: { Title: "On Sorting", JournalName: "Journal of Order", Year: "2019", Volume: "12", Issue: "3", Pages: "45-67" },
};
const korean = { tag: "김철수20", type: "Book", authors: [person("김철수")], fields: { Title: "한글 책", Year: "2020", Publisher: "한빛" } };
const crowd = { tag: "Mul21", type: "JournalArticle", authors: ["A", "B", "C", "D"].map((n) => person(n + "x", n + "y")), fields: { Title: "Many", JournalName: "J", Year: "2021" } };

test("an author text becomes people and back", () => {
  assert.deepEqual(M.authorsFromText("Smith, John Quincy; 김철수; Jane Doe"), [person("Smith", "John", "Quincy"), person("김철수"), person("Doe", "Jane")]);
  assert.equal(M.authorsToText({ authors: [person("Smith", "John", "Quincy"), person("김철수")] }), "Smith, John Quincy; 김철수");
  assert.equal(M.authorsFromText(Array.from({ length: 30 }, (_, i) => "A" + i).join(";")).length, M.MAX_AUTHORS);
});

test("the list is cleaned to the bounds of the engine", () => {
  const long = "x".repeat(M.MAX_FIELD_CHARS + 1);
  const list = M.clean({
    style: "Nope",
    sources: [
      book, { ...book, fields: { ...book.fields, Title: "again" } },
      { tag: "a b", type: "Book", fields: {} },
      { tag: "Ctl", type: "Hack", authors: [person("A\u0001")], fields: { Title: long, Evil: "x", Year: "2020" } },
    ],
  });
  assert.equal(list.style, "APA");
  assert.deepEqual(list.sources.map((s) => s.tag), ["Smi20", "Ctl"], "a repeated tag and a tag with a space are left out");
  assert.equal(list.sources[1].type, "Misc");
  assert.deepEqual(list.sources[1].authors, []);
  assert.deepEqual(list.sources[1].fields, { Year: "2020" });
  assert.equal(M.clean({ style: "APA", sources: [] }), null);
  const many = M.clean({ style: "MLA", sources: Array.from({ length: M.MAX_SOURCES + 10 }, (_, i) => ({ tag: "T" + i, type: "Book", fields: {} })) });
  assert.equal(many.sources.length, M.MAX_SOURCES);
});

test("a tag is three letters and the year, and a taken one gets a number", () => {
  assert.equal(M.makeTag(book, new Set()), "Smi20");
  assert.equal(M.makeTag(book, new Set(["Smi20"])), "Smi202");
  assert.equal(M.makeTag(korean, new Set()), "김철수20");
  assert.equal(M.makeTag({ authors: [], fields: {} }, new Set()), "Src");
  assert.ok(M.isTag("Smi20") && !M.isTag("a b") && !M.isTag("a".repeat(41)));
});

test("APA: the citation and the entries", () => {
  assert.equal(F.citation(book, "APA"), "(Smith, 2020)");
  assert.equal(F.citation(article, "APA"), "(Doe & Roe, 2019)");
  assert.equal(F.citation(crowd, "APA"), "(Ax et al., 2021)");
  assert.equal(F.citation(korean, "APA"), "(김철수, 2020)");
  assert.equal(plain(F.entry(book, "APA")), "Smith, J. Q. (2020). Deep Work (2nd ed.). Hanbit.");
  assert.equal(plain(F.entry(article, "APA")), "Doe, J., & Roe, R. (2019). On Sorting. Journal of Order, 12(3), 45-67.");
  assert.equal(plain(F.entry(korean, "APA")), "김철수 (2020). 한글 책. 한빛.");
  assert.deepEqual(F.entrySegments(F.entry(book, "APA")).filter((s) => s.italic).map((s) => s.text), ["Deep Work"]);
});

test("MLA: the citation and the entries", () => {
  assert.equal(F.citation(book, "MLA"), "(Smith)");
  assert.equal(F.citation(article, "MLA"), "(Doe and Roe)");
  assert.equal(F.citation(crowd, "MLA"), "(Ax et al.)");
  assert.equal(plain(F.entry(book, "MLA")), "Smith, John Quincy. Deep Work. 2nd ed., Hanbit, 2020.");
  assert.equal(plain(F.entry(article, "MLA")), "Doe, Jane, and Richard Roe. “On Sorting.” Journal of Order, vol. 12, no. 3, 2019, pp. 45-67.");
});

test("Chicago: the citation and the entries", () => {
  assert.equal(F.citation(book, "Chicago"), "(Smith 2020)");
  assert.equal(F.citation(article, "Chicago"), "(Doe and Roe 2019)");
  assert.equal(F.citation(crowd, "Chicago"), "(Ax et al. 2021)");
  assert.equal(plain(F.entry(book, "Chicago")), "Smith, John Quincy. 2020. Deep Work. 2nd ed. Seoul: Hanbit.");
  assert.equal(plain(F.entry(article, "Chicago")), "Doe, Jane, and Richard Roe. 2019. “On Sorting.” Journal of Order 12 (3): 45-67.");
});

test("IEEE: numbered citations and entries, in the order they are cited", () => {
  assert.equal(F.citation(book, "IEEE", 2), "[2]");
  assert.equal(plain(F.entry(book, "IEEE", 1)), "[1] J. Q. Smith, Deep Work. Seoul: Hanbit, 2020.");
  assert.equal(plain(F.entry(article, "IEEE", 2)), "[2] J. Doe and R. Roe, “On Sorting,” Journal of Order, vol. 12, no. 3, pp. 45-67, 2019.");
  assert.deepEqual(F.order([book, article], "IEEE", ["Doe19", "Smi20"]).map((s) => s.tag), ["Doe19", "Smi20"]);
  assert.deepEqual(F.order([book, article, korean], "APA", []).map((s) => s.tag), ["김철수20", "Doe19", "Smi20"], "by author, Korean collation (Korean names first)");
});

test("a source with no author or field still gives a clean entry", () => {
  const bare = { tag: "x", type: "InternetSite", authors: [], fields: { Title: "Page", URL: "https://example.org" } };
  assert.equal(plain(F.entry(bare, "APA")), "(n.d.). Page. https://example.org");
  assert.equal(F.citation(bare, "APA"), "(“Page”, n.d.)");
  for (const style of M.STYLES) assert.ok(!/(\.\.|, ,|\s\.)/.test(plain(F.entry({ tag: "y", type: "Book", authors: [], fields: { Title: "T" } }, style, 1))), style);
});

test("a hostile text stays text in an entry", () => {
  const hostile = { tag: "h", type: "Book", authors: [person("<b>x</b>")], fields: { Title: "</i><script>1</script>", Year: "2020" } };
  for (const style of M.STYLES) {
    const segments = F.entrySegments(F.entry(hostile, style, 1));
    assert.ok(segments.every((s) => typeof s.text === "string"));
    assert.ok(plain(F.entry(hostile, style, 1)).includes("<script>1</script>"));
  }
});
