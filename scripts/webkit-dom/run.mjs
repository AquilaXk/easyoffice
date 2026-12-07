// The WebUI in a real WebKit (PD-281): `node scripts/webkit-dom/run.mjs [captureDir]`. See support.mjs for what it needs
// (`EO_APP` or a debug build of the engine, `EO_PW_DIR` with playwright-core, the browser in PLAYWRIGHT_BROWSERS_PATH).
// Exit code 0 when every step passes. Captures of failed steps go to `captureDir` (default: a temp directory).
import { baseSteps } from "./base.mjs";
import { copilotDocSteps, copilotSlideSteps } from "./copilot.mjs";
import { copilotBasePointerSteps, copilotBoardPointerSteps, copilotSheetPointerSteps } from "./copilot-pointer.mjs";
import { copilotRealBaseSteps, copilotRealBoardSteps, copilotRealDocSteps, copilotRealSheetSteps, copilotRealSlideSteps } from "./copilot-real.mjs";
import { docA11yPd463Steps, sheetA11yPd463Steps, slideA11yPd463Steps } from "./a11y-pd463.mjs";
import { baseDialogSteps, boardDialogSteps, docDialogSteps, pdfDialogSteps, sheetDialogSteps, slideDialogSteps } from "./dialogs.mjs";
import { docSteps } from "./doc.mjs";
import { docPd451Steps } from "./doc-pd451.mjs";
import { docPd457Steps } from "./doc-pd457.mjs";
import { docPagesPd471Steps } from "./doc-pages-pd471.mjs";
import { pagesPd453Steps } from "./pages-pd453.mjs";
import { hwpInsertBelowSteps, hwpPointerSteps } from "./hwp.mjs";
import { hwpMenuSteps } from "./hwp-menu.mjs";
import { sheetSteps } from "./sheet.mjs";
import { sheetPd448Steps } from "./sheet-pd448.mjs";
import { sheetPd454Steps } from "./sheet-pd454.mjs";
import { sheetPd468Steps } from "./sheet-pd468.mjs";
import { sheetPd470Steps } from "./sheet-pd470.mjs";
import { slideBatchSteps } from "./slide-batch.mjs";
import { slideParitySteps } from "./slide-parity.mjs";
import { slidePd449Steps } from "./slide-pd449.mjs";
import { slidePd455Steps } from "./slide-pd455.mjs";
import { slidePd467Steps } from "./slide-pd467.mjs";
import { docReadingPd465Steps, slidePd465Steps } from "./read-select-pd465.mjs";
import { zoomSteps } from "./zoom.mjs";
import {
  findEngine,
  loadPlaywright,
  parseOnlyMode,
  parseShardSpec,
  runSteps,
  selectShardGroups,
  startEngine,
  tempCaptureDir,
} from "./support.mjs";

// Validate EO_ONLY and EO_SHARD and partition steps before spawning the engine or loading Playwright (PD-469).
const onlyMode = parseOnlyMode(process.env.EO_ONLY);
const shard = parseShardSpec(process.env.EO_SHARD);
const everything = [
  { module: "SHEET", steps: [...sheetSteps, ...sheetPd448Steps, ...sheetPd454Steps, ...sheetPd468Steps, ...sheetPd470Steps, ...sheetA11yPd463Steps, ...zoomSteps.sheet, ...sheetDialogSteps, ...copilotSheetPointerSteps, ...copilotRealSheetSteps] },
  { module: "DOC", steps: [...docSteps, ...docPd451Steps, ...docPd457Steps, ...docPagesPd471Steps, ...docA11yPd463Steps, ...docReadingPd465Steps, ...pagesPd453Steps, ...zoomSteps.doc, ...copilotDocSteps, ...copilotRealDocSteps, ...docDialogSteps] },
  { module: "HWP", steps: [...hwpMenuSteps, ...hwpInsertBelowSteps, ...hwpPointerSteps] },
  { module: "SLIDE", steps: [...slideParitySteps, ...slideBatchSteps, ...slidePd449Steps, ...slidePd455Steps, ...slideA11yPd463Steps, ...slidePd465Steps, ...slidePd467Steps, ...zoomSteps.slide, ...copilotSlideSteps, ...copilotRealSlideSteps, ...slideDialogSteps] },
  { module: "BASE", steps: [...baseSteps, ...copilotBasePointerSteps, ...copilotRealBaseSteps, ...baseDialogSteps] },
  { module: "BOARD", steps: [...copilotBoardPointerSteps, ...copilotRealBoardSteps, ...boardDialogSteps] },
  { module: "PDF", steps: pdfDialogSteps },
];
// EO_ONLY=zoom runs the screen zoom steps alone (the Linux job: the engine under test is the browser, not the whole page).
const onlyNames = onlyMode === "zoom" ? new Set(Object.values(zoomSteps).flat().map(([name]) => name)) : null;
const filtered = onlyNames
  ? everything.map((g) => ({ ...g, steps: g.steps.filter(([name]) => onlyNames.has(name)) })).filter((g) => g.steps.length)
  : everything;
const groups = selectShardGroups(filtered, shard);
if (shard) {
  const totalFiltered = filtered.reduce((sum, g) => sum + g.steps.length, 0);
  const totalSelected = groups.reduce((sum, g) => sum + g.steps.length, 0);
  console.log(`webkit-dom shard ${shard.index}/${shard.total}: ${totalSelected}/${totalFiltered} steps`);
}

const captureDir = process.argv[2] || tempCaptureDir();
const playwright = loadPlaywright();
const engine = await startEngine(findEngine());
let failed = 1;
try {
  // EO_BROWSER=chromium runs the same steps in Chromium (EO_CHROMIUM: the binary, when the cached build is not the one of the package).
  const launch = () => process.env.EO_BROWSER === "chromium"
    ? playwright.chromium.launch(process.env.EO_CHROMIUM ? { executablePath: process.env.EO_CHROMIUM } : {})
    : playwright.webkit.launch();
  failed = await runSteps({ launch, baseUrl: `http://127.0.0.1:${engine.port}`, captureDir, groups });
  if (failed) console.log(`${failed} step(s) failed, captures in ${captureDir}`);
} finally {
  await engine.stop();
}
process.exit(failed ? 1 : 0);
