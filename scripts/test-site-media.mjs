// The site's media (QA 2026-12-04): the `shot:<id>` images of the docs pages and the README's media point at files that exist, no media file is
// bigger than 5 MiB, and the rehype plugin turns a shot image into one picture with a light and a dark source.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import rehypeShot from "../docs-site/src/integrations/rehype-shot.mjs";
import { SHOT_THEME_SCRIPT } from "../docs-site/src/data/shot-theme.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const MEDIA = path.join(ROOT, "docs-site/public/media");
const MAX_BYTES = 5 * 1024 * 1024;

const walk = (dir) => fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => (entry.isDirectory() ? walk(path.join(dir, entry.name)) : [path.join(dir, entry.name)]));

test("a shot image alone in its paragraph becomes a figure with a dark and a light source", () => {
  const image = { type: "element", tagName: "img", properties: { src: "shot:sheet", alt: "표" }, children: [] };
  const tree = { type: "root", children: [{ type: "element", tagName: "p", properties: {}, children: [image] }] };
  rehypeShot()(tree);
  const [figure] = tree.children;
  assert.equal(figure.tagName, "figure");
  const [picture] = figure.children;
  const [dark, light, img] = picture.children;
  assert.equal(dark.properties.srcSet, "/media/shots/sheet-dark.webp");
  assert.equal(dark.properties.media, "(prefers-color-scheme: dark)");
  assert.equal(light.properties.srcSet, "/media/shots/sheet-light.webp");
  assert.equal(img.properties.src, "/media/shots/sheet-light.png");
  assert.equal(img.properties.alt, "표");
  assert.equal(img.properties.loading, "lazy");
});

test("other images and shot images inside a sentence are left alone", () => {
  const plain = { type: "element", tagName: "p", properties: {}, children: [{ type: "element", tagName: "img", properties: { src: "/a.png" }, children: [] }] };
  const inline = { type: "element", tagName: "p", properties: {}, children: [{ type: "text", value: "x " }, { type: "element", tagName: "img", properties: { src: "shot:doc" }, children: [] }] };
  const tree = { type: "root", children: [plain, inline] };
  rehypeShot()(tree);
  assert.deepEqual(tree.children, [plain, inline]);
});

test("the theme script moves the dark source and the lazy tiles with the site's theme", () => {
  assert.match(SHOT_THEME_SCRIPT, /source\[data-eo-dark\]/);
  assert.match(SHOT_THEME_SCRIPT, /img\[data-eo-light\]/);
  assert.match(SHOT_THEME_SCRIPT, /attributeFilter: \['data-theme'\]/);
  assert.doesNotThrow(() => new Function(SHOT_THEME_SCRIPT));
});

test("every shot used by a docs page has its light and dark files", () => {
  const pages = walk(path.join(ROOT, "docs-site/src/content/docs")).filter((file) => /\.mdx?$/.test(file));
  const ids = new Set(pages.flatMap((file) => [...fs.readFileSync(file, "utf8").matchAll(/\]\(shot:([a-z0-9-]+)\)/g)].map((match) => match[1])));
  assert.ok(ids.size >= 8, `the feature pages use ${ids.size} shots`);
  for (const id of ids) {
    for (const theme of ["light", "dark"]) {
      for (const ext of ["webp", "png"]) assert.ok(fs.existsSync(path.join(MEDIA, "shots", `${id}-${theme}.${ext}`)), `${id}-${theme}.${ext}`);
    }
  }
});

test("every media file the README or the landing page names exists", () => {
  const readme = fs.readFileSync(path.join(ROOT, "README.md"), "utf8");
  const landing = fs.readFileSync(path.join(ROOT, "docs-site/src/components/Landing.astro"), "utf8");
  const paths = new Set([...readme.matchAll(/docs-site\/public\/media\/[\w./-]+/g)].map((match) => match[0]));
  assert.ok(paths.has("docs-site/public/media/clips/hero.gif"), "the README opens with the GIF");
  for (const rel of paths) assert.ok(fs.existsSync(path.join(ROOT, rel)), rel);
  for (const match of landing.matchAll(/id: '([a-z]+)', (?:slug|label)/g)) {
    assert.ok(fs.existsSync(path.join(MEDIA, "shots", `${match[1]}-light-800.webp`)) || fs.existsSync(path.join(MEDIA, "clips", `${match[1]}.mp4`)), match[1]);
  }
});

test("a clip comes in mp4, webm and a poster for both themes, each video under 600 kB, and no media file is over 5 MiB", () => {
  const clips = fs.readdirSync(path.join(MEDIA, "clips")).filter((name) => name.endsWith(".mp4")).map((name) => name.slice(0, -4));
  assert.ok(clips.length >= 6, "three clips in two themes at least");
  for (const id of clips.filter((name) => !name.endsWith("-dark"))) assert.ok(clips.includes(`${id}-dark`), `${id} has a dark clip`);
  for (const id of clips) {
    for (const ext of ["mp4", "webm", "webp"]) assert.ok(fs.existsSync(path.join(MEDIA, "clips", `${id}.${ext}`)), `${id}.${ext}`);
    for (const ext of ["mp4", "webm"]) assert.ok(fs.statSync(path.join(MEDIA, "clips", `${id}.${ext}`)).size <= 600 * 1000, `${id}.${ext} is over 600 kB`);
  }
  for (const file of walk(MEDIA)) assert.ok(fs.statSync(file).size <= MAX_BYTES, `${path.relative(ROOT, file)} is over 5 MiB`);
});
