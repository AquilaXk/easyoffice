// Clean-room embedded slide audio/video controller (`ECMA-376-1` §§19.3, 20.1.3, `[MS-PPOINT]` `p14:media`,
// ODF 1.3 `<draw:plugin>`, `PD-404` / `PD-415`): attaches validated clips (`mp4`/`m4v`/`mov`/`mp3`/`m4a`/`wav`) to
// poster picture cards with magic-byte checks (ISO/IEC 14496-12 `ftyp`/QuickTime atoms, ID3v2/MPEG sync, RIFF/WAVE)
// and per-clip / per-deck byte budgets matching `rich_slide_media.rs`.

(function (host) {
  "use strict";

  // 삽입 > 비디오 > 내 PC의 비디오, 삽입 > 오디오 > 내 PC의 오디오 (PD-404): a clip is a picture element (its poster frame) that
  // plays `mediaId`, a clip of the registry below. The registry holds the file bytes once; undo snapshots only carry the id.
  const FORMATS = Object.freeze({
    mp4: { kind: "video", mime: "video/mp4" }, m4v: { kind: "video", mime: "video/x-m4v" }, mov: { kind: "video", mime: "video/quicktime" },
    mp3: { kind: "audio", mime: "audio/mpeg" }, m4a: { kind: "audio", mime: "audio/mp4" }, wav: { kind: "audio", mime: "audio/wav" },
  });
  const MAX_CLIP_BYTES = 8 * 1024 * 1024;
  const MAX_TOTAL_BYTES = 10 * 1024 * 1024;
  const MIN_BYTES = 12;
  const POSTER_MAX_PX = 640;
  const KIND_EXTS = Object.freeze({ video: ["mp4", "m4v", "mov"], audio: ["mp3", "m4a", "wav"] });
  const KIND_NAMES = Object.freeze({ video: "비디오", audio: "오디오" });
  // A 1x1 picture for a page that cannot draw a poster (no canvas).
  const BLANK_POSTER = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

  const u32 = (b, at) => ((b[at] << 24) >>> 0) + (b[at + 1] << 16) + (b[at + 2] << 8) + b[at + 3];
  function ascii(b, at, text) {
    for (let i = 0; i < text.length; i += 1) {
      if (b[at + i] !== text.charCodeAt(i)) return false;
    }
    return true;
  }

  function isGraphic4(b, at) {
    for (let i = at; i < at + 4; i += 1) {
      if (b[i] <= 32 || b[i] >= 127) return false;
    }
    return true;
  }

  function headerMatches(ext, b) {
    if (!(b instanceof Uint8Array) || b.length < MIN_BYTES) return false;
    const size = u32(b, 0);
    const iso = size >= 16 && size <= b.length && ascii(b, 4, "ftyp") && isGraphic4(b, 8);
    if (ext === "mp4" || ext === "m4v" || ext === "m4a") return iso;
    if (ext === "mov") return iso || (size >= 8 && (ascii(b, 4, "moov") || ascii(b, 4, "mdat") || ascii(b, 4, "wide") || ascii(b, 4, "free") || ascii(b, 4, "skip")));
    if (ext === "mp3") return (ascii(b, 0, "ID3") && b[3] < 0xff) || (b[0] === 0xff && (b[1] & 0xe0) === 0xe0 && ((b[1] >> 1) & 3) !== 0 && b[2] >> 4 !== 0xf && ((b[2] >> 2) & 3) !== 3);
    return ext === "wav" && ascii(b, 0, "RIFF") && ascii(b, 8, "WAVE");
  }

  const extOf = (name) => {
    const m = /\.([A-Za-z0-9]+)$/.exec(String(name || ""));
    const ext = m ? m[1].toLowerCase() : "";
    return Object.hasOwn(FORMATS, ext) ? ext : "";
  };

  // The clips of the open deck by id: `{ id, ext, kind, mime, bytes, url }`; `url` is made when a player first asks for it.
  const clips = new Map();
  const pendingDecodes = new Set();
  let nextId = 1;
  let deckEpoch = 0;

  // The id of the registered clip, or null when the bytes are not an allowed clip (format, header, size).
  function register(bytes, ext) {
    if (!Object.hasOwn(FORMATS, ext) || !(bytes instanceof Uint8Array) || bytes.length > MAX_CLIP_BYTES || !headerMatches(ext, bytes)) return null;
    const id = "m-" + nextId++;
    clips.set(id, { id, ext, ...FORMATS[ext], bytes, url: "" });
    return id;
  }

  function urlOf(clip) {
    if (!clip.url) {
      try { clip.url = host.URL.createObjectURL(new host.Blob([clip.bytes], { type: clip.mime })); } catch { clip.url = ""; }
    }
    return clip.url;
  }

  const clipOf = (id) => (typeof id === "string" ? clips.get(id) || null : null);

  // Bytes of the distinct clips the deck's pictures play and its transitions sound (PD-443).
  function deckBytes(deck) {
    const ids = new Set();
    for (const slide of deck || []) {
      for (const el of slide.elements || []) if (el.mediaId) ids.add(el.mediaId);
      if (slide.transitionSound?.mediaId) ids.add(slide.transitionSound.mediaId);
    }
    return [...ids].reduce((sum, id) => sum + (clipOf(id)?.bytes.length || 0), 0);
  }

  // A sound file for a transition (PD-443): the clip registered under `id` with the file name as the sound's name, or the reason it was
  // not taken (an audio format, the clip limit and the deck total of the picture clips, and the header check are the same).
  async function registerAudioFile(file, deck) {
    const ext = extOf(file?.name);
    if (!ext || FORMATS[ext].kind !== "audio") return { error: "소리를 넣지 못했습니다: " + KIND_EXTS.audio.join("·") + " 파일만 넣을 수 있습니다." };
    const epoch = deckEpoch;
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (epoch !== deckEpoch) return { error: "소리를 넣지 못했습니다." };
    if (bytes.length === 0 || bytes.length > MAX_CLIP_BYTES) return { error: "소리를 넣지 못했습니다: 최대 " + MAX_CLIP_BYTES / 1048576 + " MiB까지 넣을 수 있습니다." };
    if (!headerMatches(ext, bytes)) return { error: "소리를 넣지 못했습니다: 손상되었거나 " + ext + " 파일이 아닙니다." };
    if (deckBytes(deck) + bytes.length > MAX_TOTAL_BYTES) return { error: "전체 미디어 용량 한도(" + MAX_TOTAL_BYTES / 1048576 + " MiB)를 초과했습니다." };
    const id = register(bytes, ext);
    const name = [...String(file.name).replace(/\.[^.]+$/, "").replace(/[\u0000-\u001f\u007f-\u009f<>"&/\\]/g, "").trim()].slice(0, 64).join("");
    return id && name ? { id, name } : { error: "소리를 넣지 못했습니다." };
  }

  // Plays the sound of a transition (`{ name, mediaId }`) once and returns its player (`stopSound` ends it), or null. A page that
  // cannot play audio, or a clip that is gone, is silent.
  function playSound(sound) {
    const clip = clipOf(sound?.mediaId);
    const url = clip ? urlOf(clip) : "";
    if (!url || typeof host.Audio !== "function") return null;
    try {
      const audio = new host.Audio(url);
      void Promise.resolve(audio.play?.()).catch(() => {});
      return audio;
    } catch {
      return null;
    }
  }

  // Ends a sound `playSound` started: it stops and lets go of its source. The blob URL belongs to the clip (the registry revokes it
  // when the clip is released or the page leaves), so it stays for the next play.
  function stopSound(audio) {
    if (!audio) return;
    try {
      audio.pause?.();
      audio.removeAttribute?.("src");
      audio.load?.();
    } catch { /* an audio element that is already gone */ }
  }

  // The player of a clip picture: the poster stays the picture, a video plays in its place and an audio clip gets its bar under
  // the speaker. On a slide being edited the player takes the pointer only while its picture is selected (the first click selects
  // and drags like any object); in the show a click on it plays and does not move the show on.
  function decorate(document, card, el, options = {}) {
    const clip = clipOf(el.mediaId);
    const url = clip && !options.forPrint ? urlOf(clip) : "";
    if (!url) return;
    card.dataset.media = clip.kind;
    const player = document.createElement(clip.kind === "video" ? "video" : "audio");
    player.className = "slide-el-media slide-el-media--" + clip.kind;
    player.controls = true;
    player.setAttribute("preload", "metadata");
    player.setAttribute("src", url);
    player.setAttribute("aria-label", (el.alt || KIND_NAMES[clip.kind]) + " 재생");
    const opts = el.mediaOpts;
    if (opts) {
      if (opts.loop) player.loop = true;
      if (Number.isFinite(opts.volumePct)) {
        player.volume = Math.max(0, Math.min(1, opts.volumePct / 100));
        player.muted = opts.volumePct === 0;
      }
      if (!options.interactive && opts.autoPlay) player.autoplay = true;
      if (!options.interactive && opts.hideDuringShow) card.classList.add("is-media-hidden-show");
      const stSec = (opts.trimStartMs || 0) / 1000;
      const endSec = opts.trimEndMs !== undefined ? opts.trimEndMs / 1000 : null;
      if (stSec > 0 || endSec !== null) {
        player.addEventListener("loadedmetadata", () => { if (stSec > 0) player.currentTime = stSec; });
        player.addEventListener("timeupdate", () => {
          if (endSec !== null && player.currentTime >= endSec) {
            if (opts.loop) player.currentTime = stSec;
            else player.pause?.();
          }
        });
      }
    }
    const poster = card.querySelector(".slide-el-image");
    if (clip.kind === "video") {
      if (poster) player.setAttribute("poster", poster.getAttribute("src") || "");
      if (poster?.parentNode) {
        poster.parentNode.insertBefore(player, poster);
        poster.remove();
      } else card.appendChild(player);
    } else card.appendChild(player);
    const editing = options.interactive === true;
    if (editing && !options.selected) player.classList.add("is-passive");
    for (const type of editing ? ["mousedown"] : ["click", "dblclick", "mousedown"]) player.addEventListener(type, (ev) => ev.stopPropagation());
  }

  // One IPC request holds 16 MiB (`MAX_IPC_HTTP_BODY_BYTES`); the slides' own JSON gets this much of it.
  const IPC_BODY_BYTES = 16 * 1024 * 1024;
  const IPC_SLIDE_JSON_BYTES = 1024 * 1024;

  // The `media` table and `mediaRef`s of a save payload. Only the save call (it passes the text extractor) carries clips: the other
  // callers (layout lint, Copilot) get the pictures alone, since a `mediaRef` without its table is refused by the engine. A save
  // that would not fit one request is stopped here with a message.
  function wirePayload(payload, withBytes) {
    const utils = host.__EASYOFFICE_SHEET_UTILS__;
    const table = new Map();
    const refOf = (clip) => {
      if (!table.has(clip.id)) table.set(clip.id, { id: "med-" + (table.size + 1), ext: clip.ext, mime: clip.mime, kind: clip.kind, clip });
      return table.get(clip.id).id;
    };
    for (const slide of payload?.slides || []) {
      for (const wire of slide.elements || []) {
        const clip = wire?.kind === "image" ? clipOf(wire.mediaId) : null;
        delete wire?.mediaId;
        delete wire?.mediaKind;
        if (!clip || !withBytes) continue;
        wire.mediaRef = refOf(clip);
      }
      // The transition sound is named by `mediaRef` too (PD-443); a payload without the table has no sound.
      const sound = slide.transitionSound;
      const soundClip = sound ? clipOf(sound.mediaId) : null;
      if (soundClip && withBytes) slide.transitionSound = { name: sound.name, mediaRef: refOf(soundClip) };
      else delete slide.transitionSound;
    }
    if (table.size > 0 && utils) {
      const base64Of = (bytes) => Math.ceil(bytes / 3) * 4;
      const pictures = (payload.images || []).reduce((sum, img) => sum + String(img?.dataBase64 || "").length, 0);
      const clips = [...table.values()].reduce((sum, e) => sum + base64Of(e.clip.bytes.length), 0);
      if (pictures + clips + IPC_SLIDE_JSON_BYTES > IPC_BODY_BYTES) {
        const message = "저장할 수 없습니다: 그림과 미디어가 합쳐 " + Math.floor((IPC_BODY_BYTES - IPC_SLIDE_JSON_BYTES) / 1048576) + " MiB(Base64)를 넘습니다. 미디어나 그림을 줄이세요.";
        const fb = host.document?.getElementById?.("status-command-feedback");
        if (fb) fb.textContent = message;
        throw new Error(message);
      }
      payload.media = [...table.values()].map((e) => ({ id: e.id, ext: e.ext, dataBase64: utils.bytesToBase64(e.clip.bytes) }));
    }
    return payload;
  }

  function revokeClip(clip) {
    if (!clip?.url) return;
    try { host.URL?.revokeObjectURL?.(clip.url); } catch { /* the URL is gone with the page */ }
    clip.url = "";
  }

  function releaseClip(id) {
    const clip = clips.get(id);
    if (!clip) return;
    revokeClip(clip);
    clips.delete(id);
  }

  // Frees what the clips of the deck that is closed hold: the blob URLs and the bytes.
  function reset() {
    deckEpoch += 1;
    const cancels = [...pendingDecodes];
    pendingDecodes.clear();
    for (const cancel of cancels) cancel();
    for (const clip of clips.values()) revokeClip(clip);
    clips.clear();
  }

  host.addEventListener?.("pagehide", (ev) => {
    if (!ev?.persisted) reset();
  });

  // The deck read from a file: its `media` table registered and the pictures that name a clip pointed at it.
  function hydrate(res, slides) {
    const utils = host.__EASYOFFICE_SHEET_UTILS__;
    const byRef = new Map();
    const used = new Set();
    let totalBytes = 0;
    // A deck opened replaces the one before it, so the clips of that one are freed first.
    reset();
    for (const e of Array.isArray(res?.media) ? res.media : []) {
      const ref = typeof e?.id === "string" ? e.id : "";
      if (!ref || byRef.has(ref)) continue;
      let bytes = null;
      try { bytes = utils?.base64ToBytes(e?.dataBase64); } catch { bytes = null; }
      if (!bytes || totalBytes + bytes.length > MAX_TOTAL_BYTES) continue;
      const id = register(bytes, String(e.ext || "").toLowerCase());
      if (id) { byRef.set(ref, id); totalBytes += bytes.length; }
    }
    (res?.slides || []).forEach((raw, i) => {
      for (const rawEl of Array.isArray(raw?.elements) ? raw.elements : []) {
        const id = byRef.get(rawEl?.mediaRef);
        const el = id ? (slides[i]?.elements || []).find((x) => x.id === String(rawEl.id).trim().slice(0, 64)) : null;
        if (el) { el.mediaId = id; el.mediaKind = clipOf(id).kind; used.add(id); }
      }
      // The sound of the slide's transition (PD-443).
      const sound = raw?.transitionSound;
      const soundId = byRef.get(sound?.mediaRef);
      if (soundId && slides[i] && clipOf(soundId)?.kind === "audio") {
        slides[i].transitionSound = { name: String(sound.name ?? "").slice(0, 64), mediaId: soundId };
        used.add(soundId);
      }
    });
    for (const id of byRef.values()) {
      if (!used.has(id)) releaseClip(id);
    }
    if (Number(res?.mediaDropped) > 0) {
      const fb = host.document?.getElementById?.("status-command-feedback");
      if (fb) fb.textContent = "파일 밖 링크이거나 허용되지 않는 형식의 미디어 " + Number(res.mediaDropped) + "개는 넣지 않았습니다.";
    }
    return slides;
  }

  // The codec's save and open entry points also carry the clips (this file loads after the codec).
  const codec = host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  if (codec) {
    const serialize = codec.serializeDeckPayload, hydrateDeck = codec.hydrateDecodedDeck;
    codec.serializeDeckPayload = (deck, document, extractText) => wirePayload(serialize(deck, document, extractText), typeof extractText === "function");
    codec.hydrateDecodedDeck = (res, createEmpty) => hydrate(res, hydrateDeck(res, createEmpty));
  }

  function createSlideMedia(deps, canvas) {
    const { document } = deps;
    const say = (msg) => {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    const input = (kind) => document.getElementById("slide-" + kind + "-file-input");
    const problem = (kind) => "넣지 못했습니다: " + KIND_EXTS[kind].join("·") + " 파일만 넣을 수 있습니다.";

    function drawPoster(kind) {
      const cv = document.createElement("canvas");
      cv.width = cv.height = 64;
      const g = cv.getContext?.("2d");
      if (!g) return null;
      g.fillStyle = "#374151";
      g.fillRect(0, 0, 64, 64);
      g.fillStyle = "#ffffff";
      g.beginPath();
      if (kind === "video") { g.moveTo(24, 16); g.lineTo(46, 32); g.lineTo(24, 48); } else { g.rect(16, 24, 12, 16); g.moveTo(28, 24); g.lineTo(44, 14); g.lineTo(44, 50); g.lineTo(28, 40); }
      g.closePath();
      g.fill();
      return cv;
    }

    const canvasBase64 = (cv) => {
      try { return cv?.toDataURL?.("image/png")?.split(",")[1] || ""; } catch { return ""; }
    };

    // The frame of a video near its start, or null when the page cannot decode one (the generated poster stands in).
    function videoFrame(url) {
      if (!url || !document.createElement("canvas").getContext?.("2d")) return Promise.resolve(null);
      return new Promise((resolve) => {
        let settled = false;
        const video = document.createElement("video");
        const cancel = () => done(null);
        const done = (value) => {
          if (settled) return;
          settled = true;
          pendingDecodes.delete(cancel);
          clearTimeout(timer);
          video.removeAttribute("src");
          try { video.load?.(); } catch { /* detached video element may lack load */ }
          resolve(value);
        };
        pendingDecodes.add(cancel);
        const timer = setTimeout(() => done(null), 4000);
        video.muted = true;
        video.setAttribute("preload", "auto");
        video.addEventListener("error", () => done(null));
        video.addEventListener("loadeddata", () => {
          const cv = document.createElement("canvas");
          const scale = Math.min(1, POSTER_MAX_PX / Math.max(video.videoWidth || 1, video.videoHeight || 1));
          cv.width = Math.max(1, Math.round((video.videoWidth || 0) * scale));
          cv.height = Math.max(1, Math.round((video.videoHeight || 0) * scale));
          try {
            cv.getContext("2d").drawImage(video, 0, 0, cv.width, cv.height);
            const b64 = canvasBase64(cv);
            done(video.videoWidth > 0 && b64 ? { base64: b64, width: video.videoWidth, height: video.videoHeight } : null);
          } catch { done(null); }
        });
        video.setAttribute("src", url);
      });
    }

    async function insertFile(kind, file) {
      const ext = extOf(file?.name);
      if (!ext || FORMATS[ext].kind !== kind) return say(KIND_NAMES[kind] + problem(kind));
      const epoch = deckEpoch;
      const bytes = new Uint8Array(await file.arrayBuffer());
      if (epoch !== deckEpoch) return;
      if (bytes.length === 0 || bytes.length > MAX_CLIP_BYTES) return say(KIND_NAMES[kind] + " 넣지 못했습니다: 최대 " + MAX_CLIP_BYTES / 1048576 + " MiB까지 넣을 수 있습니다.");
      if (!headerMatches(ext, bytes)) return say(KIND_NAMES[kind] + " 넣지 못했습니다: 손상되었거나 " + ext + " 파일이 아닙니다.");
      if (deckBytes(deps.slideDeckState) + bytes.length > MAX_TOTAL_BYTES) return say("전체 미디어 용량 한도(" + MAX_TOTAL_BYTES / 1048576 + " MiB)를 초과했습니다.");
      const mediaId = register(bytes, ext);
      if (!mediaId) return say(KIND_NAMES[kind] + problem(kind));
      const frame = kind === "video" ? await videoFrame(urlOf(clipOf(mediaId))) : null;
      if (epoch !== deckEpoch || !clipOf(mediaId)) { releaseClip(mediaId); return; }
      if (deckBytes(deps.slideDeckState) + bytes.length > MAX_TOTAL_BYTES) {
        releaseClip(mediaId);
        return say("전체 미디어 용량 한도(" + MAX_TOTAL_BYTES / 1048576 + " MiB)를 초과했습니다.");
      }
      const poster = frame?.base64 || canvasBase64(drawPoster(kind)) || BLANK_POSTER;
      const stage = canvas.stageSize();
      const [natW, natH] = frame ? [frame.width, frame.height] : kind === "video" ? [16, 9] : [1, 1];
      const w = kind === "video" ? Math.round(stage.w * 0.5) : 96;
      const h = Math.max(24, Math.round((w * natH) / natW));
      const el = canvas.addElement({
        kind: "image", x: Math.round((stage.w - w) / 2), y: Math.round((stage.h - h) / 2), w, h, mime: "image/png", data: poster,
        alt: file.name.replace(/\.[^.]+$/, "").slice(0, 256), mediaId,
      });
      if (!el) releaseClip(mediaId);
      say(el ? KIND_NAMES[kind] + " 삽입" : KIND_NAMES[kind] + " 넣지 못했습니다.");
    }

    function bind() {
      for (const kind of ["video", "audio"]) {
        const el = input(kind);
        el?.addEventListener("change", () => {
          const file = el.files?.[0];
          el.value = "";
          if (file) void Promise.resolve(insertFile(kind, file)).catch(() => say(KIND_NAMES[kind] + problem(kind)));
        });
      }
    }

    function run(act) {
      const kind = act === "insert-video" ? "video" : act === "insert-audio" ? "audio" : "";
      if (!kind) return false;
      input(kind)?.click();
      return true;
    }

    return { bind, run, closeAll() {}, insertFile };
  }

  host.__EASYOFFICE_SLIDE_MEDIA__ = { FORMATS, MAX_CLIP_BYTES, MAX_TOTAL_BYTES, headerMatches, extOf, register, clipOf, deckBytes, registerAudioFile, playSound, stopSound, decorate, wirePayload, hydrate, reset };
  host.__EASYOFFICE_CREATE_SLIDE_MEDIA__ = createSlideMedia;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
