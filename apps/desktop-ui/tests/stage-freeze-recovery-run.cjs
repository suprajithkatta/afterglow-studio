const { chromium } = require(process.env.PLAYWRIGHT_MODULE_PATH || "playwright");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const root = path.resolve(__dirname, "..");
(async () => {
  const browser = await chromium.launch({
    headless: true,
    executablePath: process.env.CHROMIUM_EXECUTABLE_PATH || undefined,
    args: process.env.CHROMIUM_ARGS ? JSON.parse(process.env.CHROMIUM_ARGS) : [],
  });
  try {
    // 2560×1600 physical pixels; 240 Hz is a sampled lyric timeline, not
    // a promise that headless Chromium is presenting at the same refresh rate.
    const page = await browser.newPage({ viewport: {width:1280,height:800}, deviceScaleFactor:2 });
    await page.setContent("<html><body style='margin:0'></body></html>");
    await page.addStyleTag({content:["tokens","studio","windows"].map(f=>fs.readFileSync(path.join(root,"src","styles",f+".css"),"utf8")).join("\n")});
    await page.addScriptTag({path:process.env.STAGE_FREEZE_QA_BUNDLE || path.join(root,"node_modules",".cache","afterglow-stage-freeze-recovery.js")});
    const result=await page.evaluate(()=>window.runStageFreezeQA());
    console.log("STAGE_FREEZE_RECOVERY", JSON.stringify(result));
    assert.deepEqual(result.errors,[]);
    assert.equal(result.unhandled,0);
    assert.equal(result.webglCalls,0);
  } finally { await browser.close(); }
})().catch(error=>{console.error(error);process.exitCode=1;});