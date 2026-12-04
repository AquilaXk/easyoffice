#!/usr/bin/env node
// Rebuilds the screenshots and clips of the site and the README from the real app (QA 2026-12-04):
// `node scripts/capture-site-media.mjs [--only shots|clips] [--ids doc,sheet] [--out dir]` (--ids redoes only the named shots or clips).
// The app is the debug build of `easyoffice-app --serve` driven in a real WebKit (the harness of scripts/webkit-dom), so what needs preparing is the
// same: EO_APP or a build in target-193 / target, EO_PW_DIR with playwright-core, PLAYWRIGHT_BROWSERS_PATH, and the editor bundle
// (node scripts/build-hwp-studio.mjs) and the rhwp checkout (node scripts/checkout-rhwp.mjs). The encoders are ffmpeg, cwebp and ImageMagick (see site-media/encode.mjs).
// Output (default docs-site/public/media): shots/<module>-<light|dark>.webp and .png (the content part of the window cut to 16:10, 1280 px wide),
// shots/<module>-<scheme>-800.webp (tiles and narrow screens), clips/<id>.mp4 .webm .webp (poster) and clips/<id>-dark.* (the dark scheme),
// clips/hero.gif (the README's animated image). Every file's path and size is printed at the end.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { CLIPS, recordClip } from "./site-media/clips.mjs";
import { durationOf, encodeClip, encodeGif, encodeShot, encodeShotSmall } from "./site-media/encode.mjs";
import { ensureDir, kb, sizeOf, startSession } from "./site-media/lib.mjs";
import { SCALE, SHOTS, exportSamplePdf, takeShot } from "./site-media/shots.mjs";
import { REPO } from "./webkit-dom/support.mjs";

const SCHEMES = ["light", "dark"];
/** The clip the README's GIF is cut from. */
const GIF_CLIP = "sheet";
const GIF_MAX_SECONDS = 14;

function parseArgs(argv) {
  const options = { only: null, ids: null, out: path.join(REPO, "docs-site/public/media") };
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--only" && argv[i + 1]) options.only = argv[++i];
    else if (argv[i] === "--ids" && argv[i + 1]) options.ids = new Set(argv[++i].split(","));
    else if (argv[i] === "--out" && argv[i + 1]) options.out = path.resolve(argv[++i]);
    else throw new Error(`unknown argument: ${argv[i]}`);
  }
  if (options.only && !["shots", "clips"].includes(options.only)) throw new Error("--only takes shots or clips");
  return options;
}

async function captureShots(session, options, work, written) {
  const shotDir = ensureDir(path.join(options.out, "shots"));
  const pdfPath = await exportSamplePdf(session, work);
  for (const shot of SHOTS.filter((s) => !options.ids || options.ids.has(s.id))) {
    for (const scheme of SCHEMES) {
      const raw = path.join(work, `${shot.id}-${scheme}.raw.png`);
      await takeShot(session, shot, scheme, raw, { pdfPath });
      const cut = { crop: shot.crop, scale: SCALE };
      written.push(...encodeShot(raw, path.join(shotDir, `${shot.id}-${scheme}`), cut));
      written.push(encodeShotSmall(raw, path.join(shotDir, `${shot.id}-${scheme}-800.webp`), cut));
      fs.rmSync(raw);
      console.log(`shot ${shot.id} ${scheme}`);
    }
  }
}

async function captureClips(session, options, work, written) {
  const clipDir = ensureDir(path.join(options.out, "clips"));
  for (const clip of CLIPS.filter((c) => !options.ids || options.ids.has(c.id))) {
    for (const scheme of SCHEMES) {
      const { source, start, length } = await recordClip(session, clip, scheme, work);
      // The dark file carries the suffix; the light one keeps the plain name.
      const name = scheme === "dark" ? `${clip.id}-dark` : clip.id;
      written.push(...encodeClip(source, path.join(clipDir, name), { start, length }));
      if (clip.id === GIF_CLIP && scheme === "light") {
        written.push(encodeGif(source, path.join(clipDir, "hero.gif"), { start, length: Math.min(length, GIF_MAX_SECONDS) }));
      }
      fs.rmSync(source);
      console.log(`clip ${name} ${length.toFixed(1)} s`);
    }
  }
}

const options = parseArgs(process.argv.slice(2));
const work = fs.mkdtempSync(path.join(os.tmpdir(), "eo-site-media-"));
const session = await startSession();
const written = [];
try {
  if (options.only !== "clips") await captureShots(session, options, work, written);
  if (options.only !== "shots") await captureClips(session, options, work, written);
} finally {
  await session.stop();
  fs.rmSync(work, { recursive: true, force: true });
}

let total = 0;
for (const file of written.sort((a, b) => a.localeCompare(b))) {
  const size = sizeOf(file);
  total += size;
  const length = /\.(mp4|webm|gif)$/.test(file) ? `  ${durationOf(file).toFixed(1)} s` : "";
  console.log(`${path.relative(REPO, file)}  ${kb(size)}${length}`);
}
console.log(`${written.length} files, ${kb(total)} in total`);
