(function (host) {
  "use strict";

  // How a style writes a citation in the text and an entry of the bibliography (PD-457). The styles are APA (7th), MLA (9th),
  // Chicago (17th, author-date) and IEEE; the rules are the publication manuals' (facts of punctuation and order, not code).
  // Reuse (구현 원칙): (1) the engines that read CSL styles (the JavaScript processor is CPAL or AGPL, the Rust one MPL-2.0) and the
  // styles themselves (CC BY-SA 3.0) are not licenses this repository takes (`scripts/verify-licenses.mjs`); (2) `Intl.Collator`
  // of the platform sorts; (3) the rules are written here, one function a style and one entry template per source type.
  // An entry is a string with the italic stretches between `ITALIC_ON` and `ITALIC_OFF` (private-use marks, never in a source
  // text); `entrySegments` splits it for the DOM.

  const ITALIC_ON = "";
  const ITALIC_OFF = "";
  const NO_DATE = "n.d.";
  const M = () => host.__EASYOFFICE_DOC_CITE_MODEL__;

  // ---- names

  const hangul = (person) => M().isHangul(person.last + person.first);
  const initials = (words) => words.split(/\s+/).filter(Boolean).map((w) => Array.from(w)[0].toUpperCase() + ".").join(" ");
  const givenOf = (p) => [p.first, p.middle].filter(Boolean).join(" ");

  // `Last, F. M.` (APA) or `Last, First Middle` (the others); a Korean name is its parts as written.
  function inverted(person, full) {
    const given = givenOf(person);
    if (hangul(person) || !given) return person.last + (hangul(person) ? person.first : "");
    return person.last + ", " + (full ? given : initials(given));
  }

  // `First Middle Last`, or `F. M. Last` for IEEE.
  function natural(person, short) {
    const given = givenOf(person);
    if (hangul(person) || !given) return person.last + (hangul(person) ? person.first : "");
    return (short ? initials(given) : given) + " " + person.last;
  }

  const lastName = (person) => (hangul(person) ? person.last + person.first : person.last);
  const bare = (source) => (source.corporate ? [source.corporate] : source.authors.map(lastName));

  // `A and B`, `A, B, and C` (a serial comma when `comma`); one name stays as it is.
  function join(names, and, comma) {
    if (names.length <= 1) return names[0] ?? "";
    if (names.length === 2) return names.join(" " + and + " ");
    return names.slice(0, -1).join(", ") + (comma ? "," : "") + " " + and + " " + names[names.length - 1];
  }

  // ---- the lead of an entry (who wrote it), by style

  function leadApa(source) {
    if (source.corporate) return source.corporate;
    const names = source.authors.map((p) => inverted(p, false));
    if (names.length <= 1) return names[0] ?? "";
    if (names.length > 20) return names.slice(0, 19).join(", ") + ", . . . " + names[names.length - 1];
    return names.slice(0, -1).join(", ") + ", & " + names[names.length - 1];
  }

  function leadMla(source) {
    if (source.corporate) return source.corporate;
    const [first, ...rest] = source.authors;
    if (!first) return "";
    if (rest.length === 0) return inverted(first, true);
    if (rest.length >= 2) return inverted(first, true) + ", et al";
    return inverted(first, true) + ", and " + natural(rest[0], false);
  }

  function leadChicago(source) {
    if (source.corporate) return source.corporate;
    const names = source.authors.map((p, i) => (i === 0 ? inverted(p, true) : natural(p, false)));
    if (names.length > 10) return names.slice(0, 7).join(", ") + ", et al";
    // The first name is inverted, so the `and` of two names follows a comma too.
    return names.length === 2 ? names.join(", and ") : join(names, "and", true);
  }

  function leadIeee(source) {
    if (source.corporate) return source.corporate;
    const names = source.authors.map((p) => natural(p, true));
    return names.length > 6 ? names[0] + " et al" : join(names, "and", true);
  }

  // ---- in the text

  function citeApa(source) {
    const names = bare(source);
    const who = names.length === 0 ? "“" + (source.fields.Title ?? source.tag) + "”" : names.length === 1 ? names[0] : names.length === 2 ? names.join(" & ") : names[0] + " et al.";
    return "(" + who + ", " + (source.fields.Year ?? NO_DATE) + ")";
  }

  function citeMla(source) {
    const names = bare(source);
    const who = names.length === 0 ? "“" + (source.fields.Title ?? source.tag) + "”" : names.length === 1 ? names[0] : names.length === 2 ? names.join(" and ") : names[0] + " et al.";
    return "(" + who + ")";
  }

  function citeChicago(source) {
    const names = bare(source);
    const who = names.length === 0 ? (source.fields.Title ?? source.tag) : names.length >= 4 ? names[0] + " et al." : join(names, "and", true);
    return "(" + who + " " + (source.fields.Year ?? NO_DATE) + ")";
  }

  // ---- entries

  const f = (source, name) => source.fields[name] ?? "";
  const italic = (value) => (value ? ITALIC_ON + value + ITALIC_OFF : "");
  const quoted = (value) => (value ? "“" + value + "”" : "");
  const when = (source, parts) => parts.map((name) => f(source, name)).filter(Boolean).join(" ");
  const accessed = (source) => [f(source, "YearAccessed"), f(source, "MonthAccessed"), f(source, "DayAccessed")].filter(Boolean).join(" ");

  // The entry of APA: `Lead (Year). Title. Container. Place.`
  function entryApa(source) {
    const lead = leadApa(source);
    const date = [f(source, "Year") || NO_DATE, [f(source, "Month"), f(source, "Day")].filter(Boolean).join(" ")].filter(Boolean).join(", ");
    const head = (lead ? lead + " " : "") + "(" + date + "). ";
    const title = f(source, "Title");
    const url = f(source, "URL");
    const pages = f(source, "Pages");
    switch (source.type) {
      case "Book":
        return head + italic(title) + (f(source, "Edition") ? " (" + f(source, "Edition") + " ed.)" : "") + ". " + f(source, "Publisher") + ".";
      case "BookSection":
        return head + title + ". In " + italic(f(source, "BookTitle")) + (pages ? " (pp. " + pages + ")" : "") + ". " + f(source, "Publisher") + ".";
      case "JournalArticle":
        return head + title + ". " + italic(f(source, "JournalName")) + (f(source, "Volume") ? ", " + italic(f(source, "Volume")) : "") + (f(source, "Issue") ? "(" + f(source, "Issue") + ")" : "") + (pages ? ", " + pages : "") + ".";
      case "ArticleInAPeriodical":
        return head + title + ". " + italic(f(source, "PeriodicalTitle")) + (pages ? ", " + pages : "") + ".";
      case "ConferenceProceedings":
        return head + title + " [Conference paper]. " + [f(source, "ConferenceName"), f(source, "City")].filter(Boolean).join(", ") + ".";
      case "Report":
        return head + italic(title) + (f(source, "ReportType") ? " (" + f(source, "ReportType") + ")" : "") + ". " + f(source, "Institution") + ".";
      case "DocumentFromInternetSite":
      case "InternetSite":
        return head + italic(title) + ". " + f(source, "InternetSiteTitle") + ". " + url;
      case "Film":
        return (f(source, "ProductionCompany") ? f(source, "ProductionCompany") + " " : "") + "(" + date + "). " + italic(title) + " [Film]. " + f(source, "City") + ".";
      case "Interview":
        return head + title + " [Interview].";
      default:
        return head + italic(title) + ". " + f(source, "Publisher") + ".";
    }
  }

  function entryMla(source) {
    const lead = leadMla(source);
    const head = lead ? lead + ". " : "";
    const title = f(source, "Title");
    const year = f(source, "Year");
    const pages = f(source, "Pages");
    const tail = (parts) => parts.filter(Boolean).join(", ") + ".";
    switch (source.type) {
      case "Book":
        return head + italic(title) + ". " + tail([f(source, "Edition") ? f(source, "Edition") + " ed." : "", f(source, "Publisher"), year]);
      case "BookSection":
        return head + quoted(title + ".") + " " + italic(f(source, "BookTitle")) + ", " + tail([f(source, "Publisher"), year, pages ? "pp. " + pages : ""]);
      case "JournalArticle":
        return head + quoted(title + ".") + " " + italic(f(source, "JournalName")) + ", " + tail([f(source, "Volume") ? "vol. " + f(source, "Volume") : "", f(source, "Issue") ? "no. " + f(source, "Issue") : "", year, pages ? "pp. " + pages : ""]);
      case "ArticleInAPeriodical":
        return head + quoted(title + ".") + " " + italic(f(source, "PeriodicalTitle")) + ", " + tail([when(source, ["Day", "Month", "Year"]), pages ? "pp. " + pages : ""]);
      case "ConferenceProceedings":
        return head + quoted(title + ".") + " " + italic(f(source, "ConferenceName")) + ", " + tail([f(source, "Publisher"), year, pages ? "pp. " + pages : ""]);
      case "Report":
        return head + italic(title) + ". " + tail([f(source, "Institution"), year]);
      case "DocumentFromInternetSite":
      case "InternetSite":
        return head + quoted(title + ".") + " " + italic(f(source, "InternetSiteTitle")) + ", " + tail([when(source, ["Day", "Month", "Year"]), f(source, "URL")]);
      case "Film":
        return italic(title) + ". " + tail([f(source, "ProductionCompany"), year]);
      case "Interview":
        return head + quoted(title + ".") + " " + tail([when(source, ["Day", "Month", "Year"])]);
      default:
        return head + italic(title) + ". " + tail([f(source, "Publisher"), year]);
    }
  }

  function entryChicago(source) {
    const lead = leadChicago(source);
    const year = f(source, "Year") || NO_DATE;
    const head = (lead ? lead + ". " : "") + year + ". ";
    const title = f(source, "Title");
    const place = [f(source, "City"), f(source, "Publisher")].filter(Boolean).join(": ") + ".";
    const pages = f(source, "Pages");
    switch (source.type) {
      case "Book":
        return head + italic(title) + ". " + (f(source, "Edition") ? f(source, "Edition") + " ed. " : "") + place;
      case "BookSection":
        return head + quoted(title + ".") + " In " + italic(f(source, "BookTitle")) + (pages ? ", " + pages : "") + ". " + place;
      case "JournalArticle":
        return head + quoted(title + ".") + " " + italic(f(source, "JournalName")) + " " + f(source, "Volume") + (f(source, "Issue") ? " (" + f(source, "Issue") + ")" : "") + (pages ? ": " + pages : "") + ".";
      case "ArticleInAPeriodical":
        return head + quoted(title + ".") + " " + italic(f(source, "PeriodicalTitle")) + (when(source, ["Month", "Day"]) ? ", " + when(source, ["Month", "Day"]) : "") + (pages ? ": " + pages : "") + ".";
      case "ConferenceProceedings":
        return head + quoted(title + ".") + " " + f(source, "ConferenceName") + ". " + place;
      case "Report":
        return head + italic(title) + ". " + [f(source, "Institution"), f(source, "City")].filter(Boolean).join(", ") + ".";
      case "DocumentFromInternetSite":
      case "InternetSite":
        return head + quoted(title + ".") + " " + f(source, "InternetSiteTitle") + ". " + f(source, "URL");
      case "Film":
        return head + italic(title) + ". " + [f(source, "City"), f(source, "ProductionCompany")].filter(Boolean).join(": ") + ".";
      case "Interview":
        return head + quoted(title + ".") + " Interview.";
      default:
        return head + italic(title) + ". " + place;
    }
  }

  function entryIeee(source) {
    const lead = leadIeee(source);
    const head = lead ? lead + ", " : "";
    const title = f(source, "Title");
    const year = f(source, "Year");
    const pages = f(source, "Pages");
    const list = (parts) => parts.filter(Boolean).join(", ");
    const place = [f(source, "City"), f(source, "Publisher")].filter(Boolean).join(": ");
    switch (source.type) {
      case "Book":
        return head + italic(title) + ". " + list([place, year]) + ".";
      case "BookSection":
        return head + quoted(title + ",") + " in " + italic(f(source, "BookTitle")) + ". " + list([place, year, pages ? "pp. " + pages : ""]) + ".";
      case "JournalArticle":
        return head + quoted(title + ",") + " " + italic(f(source, "JournalName")) + ", " + list([f(source, "Volume") ? "vol. " + f(source, "Volume") : "", f(source, "Issue") ? "no. " + f(source, "Issue") : "", pages ? "pp. " + pages : "", year]) + ".";
      case "ArticleInAPeriodical":
        return head + quoted(title + ",") + " " + italic(f(source, "PeriodicalTitle")) + ", " + list([when(source, ["Month", "Day"]), year, pages ? "pp. " + pages : ""]) + ".";
      case "ConferenceProceedings":
        return head + quoted(title + ",") + " in " + italic(f(source, "ConferenceName")) + ", " + list([f(source, "City"), year, pages ? "pp. " + pages : ""]) + ".";
      case "Report":
        return head + italic(title) + ", " + list([f(source, "Institution"), f(source, "City"), f(source, "ReportType"), year]) + ".";
      case "DocumentFromInternetSite":
      case "InternetSite":
        return head + quoted(title + ",") + " " + f(source, "InternetSiteTitle") + ". " + f(source, "URL") + (accessed(source) ? " (accessed " + accessed(source) + ")." : "");
      case "Film":
        return italic(title) + ". " + list([f(source, "City"), f(source, "ProductionCompany"), year]) + ".";
      default:
        return head + italic(title) + ". " + list([place, year]) + ".";
    }
  }

  const BY_STYLE = {
    APA: { cite: citeApa, entry: entryApa },
    MLA: { cite: citeMla, entry: entryMla },
    Chicago: { cite: citeChicago, entry: entryChicago },
    IEEE: { cite: null, entry: entryIeee },
  };

  // An entry cleaned of what empty fields leave: a doubled stop or comma, a space before a stop, an empty pair of marks.
  function tidy(text) {
    return text
      .replaceAll(/\s+([.,])/g, "$1")
      .replaceAll(/(?:,\s*)+([.,])/g, "$1")
      .replaceAll(/([.?!])(?)\./g, "$1$2")
      .replaceAll(//g, "")
      .replaceAll(/\s{2,}/g, " ")
      .replace(/^[\s.,]+/, "")
      .trim();
  }

  // The text a citation of `source` shows in `style`; `number` is the place of its entry for IEEE.
  function citation(source, style, number) {
    const rule = BY_STYLE[style] ?? BY_STYLE.APA;
    return rule.cite ? rule.cite(source) : "[" + number + "]";
  }

  // The entry of `source` in `style` as text with the italic marks; IEEE puts its number first.
  function entry(source, style, number) {
    const rule = BY_STYLE[style] ?? BY_STYLE.APA;
    return (style === "IEEE" ? "[" + number + "] " : "") + tidy(rule.entry(source));
  }

  // The entry as `[{ text, italic }]` stretches for the DOM.
  function entrySegments(text) {
    const out = [];
    let on = false;
    for (const part of text.split(/([])/)) {
      if (part === ITALIC_ON) on = true;
      else if (part === ITALIC_OFF) on = false;
      else if (part) out.push({ text: part, italic: on });
    }
    return out;
  }

  // The sources in the order of the list of `style`: IEEE in the order they are cited (`cited` is the tags in that order), the
  // others by author (Korean collation), then year, then title.
  function order(sources, style, cited) {
    if (style === "IEEE") {
      const place = new Map(cited.map((tag, i) => [tag, i]));
      return [...sources].sort((a, b) => place.get(a.tag) - place.get(b.tag));
    }
    const collator = new Intl.Collator("ko");
    const key = (s) => (s.corporate || bare(s).join(" ") || f(s, "Title")).toLowerCase();
    return [...sources].sort((a, b) => collator.compare(key(a), key(b)) || collator.compare(f(a, "Year"), f(b, "Year")) || collator.compare(f(a, "Title"), f(b, "Title")));
  }

  host.__EASYOFFICE_DOC_CITE_FORMAT__ = { citation, entry, entrySegments, order, tidy, ITALIC_ON, ITALIC_OFF };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
