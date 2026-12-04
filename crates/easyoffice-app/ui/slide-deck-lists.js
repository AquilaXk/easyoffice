(function (host) {
  "use strict";

  // The lists a deck keeps beside its slides (PD-445): the custom slide shows (`p:custShowLst`, ODF `presentation:show`) and the
  // sections (`p14:sectionLst`, not saved to ODP). In the editor a slide carries an id of its own (`uid`, never saved) and a custom
  // show names its slides by it, so moving, copying and deleting slides leaves the lists right: an id the deck no longer has is dropped
  // whenever the list is read. Every slide keeps a copy of the shows (`shows`, as every slide keeps the deck's other settings; the
  // first slide that has one is the deck's); a section starts at the slide that carries its marker (`section`: `{ name, collapsed }`),
  // so it moves, copies and goes with that slide. The wire form is the file engine's: slide places (0-based) instead of ids.
  // Limits are the file engine's (`MAX_CUSTOM_SHOWS`, `MAX_SHOW_SLIDES`, `MAX_SECTIONS`, `MAX_SHAPE_NAME_CHARS`).
  const MAX_SHOWS = 64;
  const MAX_SHOW_SLIDES = 2000;
  const MAX_SECTIONS = 128;
  const DEFAULT_SECTION = "제목 없는 구역";
  const FIRST_SECTION = "기본 구역";
  const cleanName = (raw) => host.__EASYOFFICE_SLIDE_FX__.cleanObjectName(raw);

  let counter = 0;
  const newUid = () => "u" + Date.now().toString(36) + (counter++).toString(36) + Math.random().toString(36).slice(2, 6);

  // Every slide gets an id, and a slide that shares its id with an earlier one (a copy) a new one.
  function ensureUids(deck) {
    const seen = new Set();
    for (const slide of deck) {
      if (typeof slide.uid !== "string" || slide.uid === "" || seen.has(slide.uid)) slide.uid = newUid();
      seen.add(slide.uid);
    }
  }

  // `raw` as shows over the slide ids in `live`: a clean unique name, the ids that are live (at most the limit) and no empty show.
  function normalizeShows(raw, live) {
    const taken = new Set();
    const out = [];
    for (const show of (Array.isArray(raw) ? raw : []).slice(0, MAX_SHOWS)) {
      const uids = (Array.isArray(show?.uids) ? show.uids : []).filter((u) => live.has(u)).slice(0, MAX_SHOW_SLIDES);
      if (uids.length === 0) continue;
      const base = cleanName(show.name) || "쇼 " + (out.length + 1);
      let name = base;
      for (let n = 2; taken.has(name); n += 1) name = [...base].slice(0, 64 - String(n).length - 3).join("") + " (" + n + ")";
      taken.add(name);
      out.push({ name, uids });
    }
    return out;
  }

  const liveUids = (deck) => new Set(deck.map((s) => s.uid));

  // The custom shows of the deck.
  function showsOf(deck) {
    ensureUids(deck);
    return normalizeShows(deck.find((s) => Array.isArray(s.shows))?.shows, liveUids(deck));
  }

  // Puts `shows` on every slide.
  function setShows(deck, shows) {
    ensureUids(deck);
    const norm = normalizeShows(shows, liveUids(deck));
    for (const slide of deck) slide.shows = structuredClone(norm);
    return norm;
  }

  // The markers of the sections made right: a first section when any slide starts one, clean names, at most the limit.
  function normalizeSections(deck) {
    let count = 0;
    for (const slide of deck) {
      if (!slide.section || typeof slide.section !== "object") {
        delete slide.section;
        continue;
      }
      count += 1;
      if (count > MAX_SECTIONS) {
        delete slide.section;
        continue;
      }
      const marker = { name: cleanName(slide.section.name) || DEFAULT_SECTION };
      if (slide.section.collapsed === true) marker.collapsed = true;
      slide.section = marker;
    }
    if (count > 0 && deck[0] && !deck[0].section) deck[0].section = { name: FIRST_SECTION };
  }

  // The sections as `{ start, end, name, collapsed }` (`end` is one past the last slide), in deck order.
  function sectionRanges(deck) {
    normalizeSections(deck);
    const starts = deck.flatMap((s, i) => (s.section ? [i] : []));
    return starts.map((start, k) => ({ start, end: starts[k + 1] ?? deck.length, name: deck[start].section.name, collapsed: deck[start].section.collapsed === true }));
  }

  // `customShows` and `sections` of the save payload.
  function listsWire(deck) {
    ensureUids(deck);
    const place = new Map(deck.map((s, i) => [s.uid, i]));
    const out = {};
    const shows = showsOf(deck).map((s) => ({ name: s.name, slides: s.uids.map((u) => place.get(u)) }));
    if (shows.length > 0) out.customShows = shows;
    const sections = sectionRanges(deck).map((r) => ({ name: r.name, first: r.start }));
    if (sections.length > 0) out.sections = sections;
    return out;
  }

  // The lists of an open result (`res`) put on the slides just read: a place past the last slide is dropped.
  function hydrateLists(res, slides) {
    ensureUids(slides);
    const shows = (Array.isArray(res?.customShows) ? res.customShows : []).slice(0, MAX_SHOWS).map((s) => ({
      name: s?.name,
      uids: (Array.isArray(s?.slides) ? s.slides : []).slice(0, MAX_SHOW_SLIDES).flatMap((i) => (Number.isInteger(i) && slides[i] ? [slides[i].uid] : [])),
    }));
    if (shows.length > 0) setShows(slides, shows);
    for (const sec of (Array.isArray(res?.sections) ? res.sections : []).slice(0, MAX_SECTIONS)) {
      if (Number.isInteger(sec?.first) && slides[sec.first]) slides[sec.first].section = { name: cleanName(sec.name) || DEFAULT_SECTION };
    }
    normalizeSections(slides);
    return slides;
  }

  const codec = host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  if (codec) {
    const serialize = codec.serializeDeckPayload;
    const hydrate = codec.hydrateDecodedDeck;
    codec.serializeDeckPayload = (deck, document, extractText) => Object.assign(serialize(deck, document, extractText), listsWire(deck));
    codec.hydrateDecodedDeck = (res, createEmpty) => hydrateLists(res, hydrate(res, createEmpty));
  }

  host.__EASYOFFICE_SLIDE_LISTS__ = {
    MAX_SHOWS, MAX_SHOW_SLIDES, MAX_SECTIONS, DEFAULT_SECTION, FIRST_SECTION,
    newUid, ensureUids, normalizeShows, showsOf, setShows, normalizeSections, sectionRanges, listsWire, hydrateLists,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
