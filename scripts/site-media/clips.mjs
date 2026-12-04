// The clips: a recording of one scene each, typed at a human pace with the pointer gliding to every button and menu entry.
// The recordings are of the real app at 1280x800, in the light and in the dark scheme. The copilot has no clip: it needs a connected model, and an answer
// played from a fixture would be a staged one.
import fs from "node:fs";
import path from "node:path";
import { insertChart, sumAndFill, typeTable } from "./sheet-scene.mjs";
import { writeReport } from "./doc-scene.mjs";
import { insertSlideChart, writeSlide } from "./slide-scene.mjs";
import { editTitle, openSample } from "./hwp-scene.mjs";
import { CLIP, READY, finish, openModule, sleep } from "./lib.mjs";

const HOLD_END_MS = 1800;

export const CLIPS = [
  { id: "doc", module: "DOC", caption: "document", scene: (page) => writeReport(page, 30) },
  {
    id: "sheet",
    module: "SHEET",
    caption: "sheet",
    scene: async (page) => {
      await typeTable(page, 35);
      await sumAndFill(page, 45);
      await insertChart(page);
    },
  },
  {
    id: "hwp",
    module: "HWP",
    caption: "hwp",
    scene: async (page) => {
      await openSample(page);
      await editTitle(page, 90);
    },
  },
  {
    id: "slide",
    module: "SLIDE",
    caption: "slide",
    scene: async (page) => {
      await writeSlide(page, 45);
      await insertSlideChart(page, 40);
    },
  },
];

/** Records `clip` in `scheme` and returns `{ source, start, length }`: the recording and the span of it that holds the scene. */
export async function recordClip(session, clip, scheme, dir) {
  const run = await openModule(session, { module: clip.module, scheme, viewport: CLIP, cursor: true, video: dir, waitFor: READY[clip.module] });
  // The page fades in as it loads: the cut starts after that.
  const start = (run.readyAt - run.pageAt) / 1000 + 0.5;
  await sleep(700);
  await clip.scene(run.page);
  await sleep(HOLD_END_MS);
  const length = (Date.now() - run.readyAt) / 1000 - 0.5;
  const recorded = await finish(run);
  const source = path.join(dir, `${clip.id}-${scheme}.webm`);
  fs.renameSync(recorded, source);
  return { source, start, length };
}
