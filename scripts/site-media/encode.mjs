// Encoders of scripts/capture-site-media.mjs: ffmpeg for the clips (H.264 mp4, VP9 webm, the README GIF in two passes), cwebp and ImageMagick for
// the screenshots. The tools are looked up on PATH (Homebrew puts them in /opt/homebrew/bin); EO_FFMPEG, EO_CWEBP and EO_MAGICK name other binaries.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const BIN_DIRS = ["/opt/homebrew/bin", "/usr/local/bin"];
const tool = (name, env) => process.env[env] || BIN_DIRS.map((dir) => path.join(dir, name)).find((file) => fs.existsSync(file)) || name;
const FFMPEG = tool("ffmpeg", "EO_FFMPEG");
const FFPROBE = tool("ffprobe", "EO_FFPROBE");
const CWEBP = tool("cwebp", "EO_CWEBP");
const MAGICK = tool("magick", "EO_MAGICK");

// WebKit's recording of a 1280x800 page fills 1254x785 of the frame and leaves the rest black (right and bottom). The cut keeps the filled part.
const RECORDING_CROP = "crop=1252:782:0:0";

const run = (bin, args) => execFileSync(bin, args, { stdio: ["ignore", "pipe", "pipe"], maxBuffer: 64 * 1024 * 1024 });
const ffmpeg = (args) => run(FFMPEG, ["-hide_banner", "-loglevel", "error", "-y", ...args]);

/** Length of a video in seconds. */
export function durationOf(file) {
  return Number(run(FFPROBE, ["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1", file]).toString());
}

/** ImageMagick arguments that cut `crop` (`x`, `y`, `w` in CSS px, 16:10) out of a capture taken at `scale`x. */
const cropArgs = ({ x, y, w }, scale) => {
  const h = Math.round(w * 0.625);
  return ["-crop", `${w * scale}x${h * scale}+${x * scale}+${y * scale}`, "+repage"];
};

/** The cut of a capture, scaled to `width` px: a lossy WebP and a PNG alternative of 256 colors at most (the window chrome is flat color). */
export function encodeShot(rawPng, outBase, { crop, scale, width = 1280, webpQuality = 82 }) {
  const scaled = `${outBase}.scaled.png`;
  run(MAGICK, [rawPng, ...cropArgs(crop, scale), "-filter", "Lanczos", "-resize", `${width}x`, "-strip", scaled]);
  run(CWEBP, ["-quiet", "-q", String(webpQuality), "-m", "6", "-sharp_yuv", scaled, "-o", `${outBase}.webp`]);
  run(MAGICK, [scaled, "-dither", "None", "-colors", "256", "-define", "png:compression-level=9", "-strip", `PNG8:${outBase}.png`]);
  fs.rmSync(scaled);
  return [`${outBase}.webp`, `${outBase}.png`];
}

/** A smaller WebP of the same cut (tiles and the srcset candidate for narrow screens). */
export function encodeShotSmall(rawPng, outFile, { crop, scale, width = 800, webpQuality = 80 }) {
  const scaled = `${outFile}.scaled.png`;
  run(MAGICK, [rawPng, ...cropArgs(crop, scale), "-filter", "Lanczos", "-resize", `${width}x`, "-strip", scaled]);
  run(CWEBP, ["-quiet", "-q", String(webpQuality), "-m", "6", "-sharp_yuv", scaled, "-o", outFile]);
  fs.rmSync(scaled);
  return outFile;
}

/**
 * Cuts `source` (the browser's recording) from `start` for `length` seconds and writes outBase.mp4, outBase.webm and the poster outBase.webp.
 * The poster is a frame near the end, where the work is on screen.
 */
export function encodeClip(source, outBase, { start, length, width = 1280, crfMp4 = 28, crfWebm = 40 }) {
  const cut = ["-ss", start.toFixed(2), "-i", source, "-t", length.toFixed(2), "-an", "-vf", `${RECORDING_CROP},fps=25,scale=${width}:-2:flags=lanczos`];
  ffmpeg([...cut, "-c:v", "libx264", "-preset", "slow", "-crf", String(crfMp4), "-pix_fmt", "yuv420p", "-movflags", "+faststart", `${outBase}.mp4`]);
  ffmpeg([...cut, "-c:v", "libvpx-vp9", "-crf", String(crfWebm), "-b:v", "0", "-row-mt", "1", "-pix_fmt", "yuv420p", `${outBase}.webm`]);
  const frame = `${outBase}.poster.png`;
  ffmpeg(["-ss", (start + length - 0.4).toFixed(2), "-i", source, "-frames:v", "1", "-vf", `${RECORDING_CROP},scale=${width}:-2:flags=lanczos`, frame]);
  run(CWEBP, ["-quiet", "-q", "80", "-m", "6", frame, "-o", `${outBase}.webp`]);
  fs.rmSync(frame);
  return [`${outBase}.mp4`, `${outBase}.webm`, `${outBase}.webp`];
}

/** The README's animated image: palettegen and paletteuse in two passes over the cut. */
export function encodeGif(source, outFile, { start, length, width = 800, fps = 10, colors = 128 }) {
  const palette = `${outFile}.palette.png`;
  const chain = `${RECORDING_CROP},fps=${fps},scale=${width}:-1:flags=lanczos`;
  const cut = ["-ss", start.toFixed(2), "-t", length.toFixed(2), "-i", source];
  // The screen is flat color and thin light lines: no dithering keeps the lines clean, and the palette is built over the whole cut.
  ffmpeg([...cut, "-vf", `${chain},palettegen=max_colors=${colors}:stats_mode=full`, palette]);
  ffmpeg([...cut, "-i", palette, "-lavfi", `${chain} [x]; [x][1:v] paletteuse=dither=none`, "-loop", "0", outFile]);
  fs.rmSync(palette);
  return outFile;
}
