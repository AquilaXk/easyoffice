(function (host) {
  "use strict";

  // The sources of the citations of the word processor window (PD-457): what a document keeps as `eoWordMeta.bibliography`
  // (`{ style, sources: [{ tag, type, authors: [{ last, first, middle }], corporate, fields: { Title: "…" } }] }`, the shape the
  // engine's `bibliography` payload has, `rich_bibliography.rs`). The bounds are the engine's: at most 500 sources of at most 20
  // authors with distinct tags, texts without control characters of at most 512 characters (a part of a name 128), only the
  // listed types and fields. The 원본 만들기 form, the author text (`성, 이름; 성, 이름`) and the tags are made here.

  const MAX_SOURCES = 500;
  const MAX_AUTHORS = 20;
  const MAX_FIELD_CHARS = 512;
  const MAX_NAME_CHARS = 128;
  const MAX_TAG_CHARS = 40;
  const STYLES = ["APA", "MLA", "Chicago", "IEEE"];
  const DEFAULT_STYLE = "APA";
  const TAG_RE = /^[\p{L}\p{N}_-]{1,40}$/u;
  const CONTROL_RE = /\p{Cc}/u;

  // The labels of the fields of the 원본 만들기 form (the elements of the bibliography schema).
  const FIELD_LABELS = {
    Title: "제목", Year: "연도", Month: "월", Day: "일", Publisher: "출판사", City: "도시", StateProvince: "시·도", CountryRegion: "국가",
    Edition: "판", Volume: "권", Issue: "호", Pages: "쪽", URL: "URL", JournalName: "저널 이름", PeriodicalTitle: "정기 간행물 제목",
    BookTitle: "책 제목", ConferenceName: "학술 대회 이름", Institution: "기관", ReportType: "보고서 종류", ProductionCompany: "제작사",
    InternetSiteTitle: "인터넷 사이트 제목", YearAccessed: "접속 연도", MonthAccessed: "접속 월", DayAccessed: "접속 일", Comments: "설명",
  };
  const GENERIC_FIELDS = ["Title", "Year", "Publisher", "City", "URL"];
  const ACCESSED = ["YearAccessed", "MonthAccessed", "DayAccessed"];

  // The source types in the order of the form: the id of the schema, the label and the fields the form shows.
  const TYPES = [
    { id: "Book", label: "책", fields: ["Title", "Year", "City", "Publisher", "Edition"] },
    { id: "BookSection", label: "책의 일부", fields: ["Title", "BookTitle", "Pages", "Year", "City", "Publisher"] },
    { id: "JournalArticle", label: "저널 기사", fields: ["Title", "JournalName", "Year", "Volume", "Issue", "Pages"] },
    { id: "ArticleInAPeriodical", label: "정기 간행물 기사", fields: ["Title", "PeriodicalTitle", "Year", "Month", "Day", "Pages"] },
    { id: "ConferenceProceedings", label: "학술 대회 자료", fields: ["Title", "ConferenceName", "Year", "City", "Publisher", "Pages"] },
    { id: "Report", label: "보고서", fields: ["Title", "Institution", "ReportType", "Year", "City"] },
    { id: "SoundRecording", label: "음향 녹음", fields: GENERIC_FIELDS },
    { id: "Performance", label: "공연", fields: GENERIC_FIELDS },
    { id: "Art", label: "예술 작품", fields: GENERIC_FIELDS },
    { id: "DocumentFromInternetSite", label: "인터넷 사이트 문서", fields: ["Title", "InternetSiteTitle", "Year", "Month", "Day", "URL", ...ACCESSED] },
    { id: "InternetSite", label: "웹 사이트", fields: ["Title", "Year", "Month", "Day", "URL", ...ACCESSED] },
    { id: "Film", label: "영화", fields: ["Title", "ProductionCompany", "Year", "City"] },
    { id: "Interview", label: "인터뷰", fields: ["Title", "Year", "Month", "Day"] },
    { id: "Patent", label: "특허", fields: GENERIC_FIELDS },
    { id: "ElectronicSource", label: "전자 원본", fields: GENERIC_FIELDS },
    { id: "Case", label: "사례", fields: GENERIC_FIELDS },
    { id: "Misc", label: "기타", fields: GENERIC_FIELDS },
  ];
  const typeOf = (id) => TYPES.find((t) => t.id === id) ?? TYPES[TYPES.length - 1];

  const text = (value, max) => (typeof value === "string" && value.length > 0 && Array.from(value).length <= max && !CONTROL_RE.test(value) ? value : "");

  function cleanPerson(raw) {
    const person = { last: text(raw?.last, MAX_NAME_CHARS), first: text(raw?.first, MAX_NAME_CHARS), middle: text(raw?.middle, MAX_NAME_CHARS) };
    return person.last || person.first ? person : null;
  }

  // A source as the engine keeps it, or null: the tag a word, the type one of the list (else 기타), the authors and the fields cut to
  // the listed ones.
  function cleanSource(raw) {
    if (!raw || typeof raw.tag !== "string" || !TAG_RE.test(raw.tag)) return null;
    const source = { tag: raw.tag, type: typeOf(raw.type).id, authors: [], fields: {} };
    if (Array.isArray(raw.authors)) {
      for (const person of raw.authors.slice(0, MAX_AUTHORS)) {
        const clean = cleanPerson(person);
        if (clean) source.authors.push(clean);
      }
    }
    const corporate = text(raw.corporate, MAX_FIELD_CHARS);
    if (corporate && source.authors.length === 0) source.corporate = corporate;
    for (const name of Object.keys(FIELD_LABELS)) {
      const value = text(raw.fields?.[name]?.trim?.(), MAX_FIELD_CHARS);
      if (value) source.fields[name] = value;
    }
    return source;
  }

  // The list as the editor keeps it, or null when it has no sources and the default style (nothing to keep).
  function clean(raw) {
    if (!raw || typeof raw !== "object") return null;
    const style = STYLES.includes(raw.style) ? raw.style : DEFAULT_STYLE;
    const tags = new Set();
    const sources = [];
    for (const item of Array.isArray(raw.sources) ? raw.sources : []) {
      const source = cleanSource(item);
      if (!source || tags.has(source.tag) || sources.length >= MAX_SOURCES) continue;
      tags.add(source.tag);
      sources.push(source);
    }
    return sources.length === 0 && style === DEFAULT_STYLE ? null : { style, sources };
  }

  // ---- the author text of the form: `성, 이름 중간; 성, 이름`, a name without a comma is `이름 성` (a Latin name) or a whole name

  const HANGUL_RE = /[ᄀ-ᇿ㄰-㆏가-힯]/;
  const isHangul = (value) => HANGUL_RE.test(value);

  function personFromText(entry) {
    const comma = entry.indexOf(",");
    const split = (rest) => {
      const words = rest.split(/\s+/).filter(Boolean);
      return { first: words[0] ?? "", middle: words.slice(1).join(" ") };
    };
    if (comma >= 0) return { last: entry.slice(0, comma).trim(), ...split(entry.slice(comma + 1)) };
    const words = entry.split(/\s+/).filter(Boolean);
    if (words.length < 2 || isHangul(entry)) return { last: entry, first: "", middle: "" };
    return { last: words[words.length - 1], ...split(words.slice(0, -1).join(" ")) };
  }

  // The people of an author text (at most MAX_AUTHORS), each cleaned.
  function authorsFromText(value) {
    return String(value ?? "")
      .split(/[;；]/)
      .map((entry) => entry.trim())
      .filter(Boolean)
      .slice(0, MAX_AUTHORS)
      .map(personFromText)
      .map(cleanPerson)
      .filter(Boolean);
  }

  function authorsToText(source) {
    if (source.corporate) return source.corporate;
    return source.authors.map((p) => [p.last, [p.first, p.middle].filter(Boolean).join(" ")].filter(Boolean).join(", ")).join("; ");
  }

  // ---- tags

  // A tag for `source` that no tag of `taken` (a Set) has: three letters of the first author or of the title and the last two digits
  // of the year (`Kim20`), a number added when the tag is taken.
  function makeTag(source, taken) {
    const lead = source.authors[0]?.last || source.corporate || source.fields.Title || "";
    const letters = Array.from(lead).filter((c) => /[\p{L}\p{N}]/u.test(c)).slice(0, 3).join("") || "Src";
    const year = /\d{4}/.exec(source.fields.Year ?? "")?.[0].slice(2) ?? "";
    const base = (letters + year).slice(0, MAX_TAG_CHARS - 3);
    let tag = base;
    for (let n = 2; taken.has(tag); n += 1) tag = base + n;
    return tag;
  }

  host.__EASYOFFICE_DOC_CITE_MODEL__ = {
    MAX_SOURCES, MAX_AUTHORS, MAX_FIELD_CHARS, MAX_NAME_CHARS, MAX_TAG_CHARS, STYLES, DEFAULT_STYLE, TYPES, FIELD_LABELS,
    typeOf, clean, cleanSource, authorsFromText, authorsToText, makeTag, isHangul, isTag: (tag) => TAG_RE.test(String(tag)),
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
