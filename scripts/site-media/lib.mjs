// Shared pieces of scripts/capture-site-media.mjs: the app in a real WebKit (the harness of scripts/webkit-dom) with a real pointer.
// Every scene works the real controls of the app: the pointer glides to an element and presses it, keys are typed one at a time.
// The cursor in the recordings is a small marker the page draws at the pointer's position (a recorded page has no operating system cursor);
// nothing else on the page is added or changed.
import fs from "node:fs";
import path from "node:path";
import { findEngine, loadPlaywright, sleep, startEngine } from "../webkit-dom/support.mjs";

export { sleep };

/** Viewport of the screenshots (CSS px). The captures are taken at device scale factor 2 and scaled down to this width. */
export const SHOT = { width: 1600, height: 1000 };
/** Viewport and video size of the clips. */
export const CLIP = { width: 1280, height: 800 };
const SETTLE_MS = 400;
const MARKER = "eo-media-pointer";

/** Draws a marker at the pointer; runs before the page's own scripts. */
function pointerMarker(id) {
  const place = (x, y, down) => {
    let el = document.getElementById(id);
    if (!el) {
      el = document.createElement("div");
      el.id = id;
      el.setAttribute("aria-hidden", "true");
      el.style.cssText = "position:fixed;left:0;top:0;width:18px;height:18px;margin:-9px 0 0 -9px;border-radius:50%;pointer-events:none;z-index:2147483647;border:2px solid #fff;background:rgba(37,99,235,.55);box-shadow:0 0 0 1px rgba(15,23,42,.55);transition:transform 80ms";
      (document.body || document.documentElement).appendChild(el);
    }
    el.style.left = `${x}px`;
    el.style.top = `${y}px`;
    el.style.transform = down ? "scale(.7)" : "scale(1)";
  };
  window.addEventListener("mousemove", (e) => place(e.clientX, e.clientY, e.buttons > 0), true);
  window.addEventListener("mousedown", (e) => place(e.clientX, e.clientY, true), true);
  window.addEventListener("mouseup", (e) => place(e.clientX, e.clientY, false), true);
}

/** The engine and the browser of one run. `stop()` ends both. */
export async function startSession() {
  const playwright = loadPlaywright();
  const engine = await startEngine(findEngine());
  const browser = await playwright.webkit.launch();
  return {
    baseUrl: `http://127.0.0.1:${engine.port}`,
    browser,
    async stop() {
      await browser.close().catch(() => {});
      await engine.stop();
    },
  };
}

/**
 * A fresh page of `module` in the given scheme. With `video` (a directory) the page is recorded at CLIP size; `cursor` draws the pointer marker.
 * `waitFor` is the selector that says the module is ready.
 */
export async function openModule(session, { module, scheme, viewport, scale = 1, video = null, cursor = false, waitFor = null }) {
  const context = await session.browser.newContext({
    viewport,
    deviceScaleFactor: scale,
    colorScheme: scheme,
    ...(video ? { recordVideo: { dir: video, size: viewport } } : {}),
  });
  if (cursor) await context.addInitScript(pointerMarker, MARKER);
  const page = await context.newPage();
  const pageAt = Date.now();
  page.setDefaultTimeout(30000);
  await page.goto(`${session.baseUrl}/?module=${module}&win=site-media`);
  if (waitFor) await page.waitForSelector(waitFor);
  await sleep(SETTLE_MS);
  // `readyAt - pageAt` is how far into the recording the module is up; the clips are cut from there.
  return { page, context, pageAt, readyAt: Date.now() };
}

export const READY = {
  DOC: "#doc-editor",
  SHEET: "#pane-sheet td[data-cell]",
  SLIDE: "#slide-thumb-list .slide-thumb",
  HWP: "#hwp-frame",
  BASE: "#pane-base .base-grid-table",
  BOARD: "#board-viewport",
  PDF: "#pane-pdf",
  CONV: "#conv-source-file",
  START: "body",
};

/** Glides the pointer to the middle of `target` (a locator or a selector) in small steps and returns the point. */
export async function glide(page, target, { steps = 18, dx = 0, dy = 0 } = {}) {
  const locator = (typeof target === "string" ? page.locator(target) : target).first();
  await locator.scrollIntoViewIfNeeded();
  const box = await locator.boundingBox();
  if (!box) throw new Error(`no box for ${target}`);
  const x = box.x + box.width / 2 + dx;
  const y = box.y + box.height / 2 + dy;
  await page.mouse.move(x, y, { steps });
  return { x, y };
}

/** Glides to `target`, pauses a beat and presses it with the real pointer. */
export async function press(page, target, { pause = 220, ...options } = {}) {
  const at = await glide(page, target, options);
  await sleep(pause);
  await page.mouse.down();
  await sleep(70);
  await page.mouse.up();
  return at;
}

/** Opens a menu of the menu bar and presses one of its entries by label. */
export async function chooseMenu(page, menu, entry) {
  // `:text-is()` matches the whole text exactly, so no pattern is built from the label.
  await press(page, page.locator(`.studio-menubar .menu-title:visible:text-is(${JSON.stringify(menu)})`));
  await sleep(250);
  await press(page, page.locator(`.menu-dropdown .md-label:visible:text-is(${JSON.stringify(entry)})`));
}

/** Types `text` one key at a time. */
export async function typeKeys(page, text, delay = 55) {
  await page.keyboard.type(text, { delay });
}

/** Cell `ref` of the sheet. */
export const cell = (page, ref) => page.locator(`#pane-sheet td[data-cell="${ref}"]`);

/** Closes the context (a recording is written then) and returns the path of its video, or null. */
export async function finish({ page, context }) {
  const video = page.video();
  await context.close();
  return video ? video.path() : null;
}

export function ensureDir(dir) {
  fs.mkdirSync(dir, { recursive: true });
  return dir;
}

export const sizeOf = (file) => fs.statSync(file).size;
export const kb = (bytes) => `${(bytes / 1024).toFixed(0)} kB`;
export const join = path.join;
