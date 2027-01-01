const { chromium } = require(process.env.PLAYWRIGHT_MODULE_PATH || 'playwright');
const path = require('node:path');
const assert = require('node:assert/strict');
(async()=>{
  const browser = await chromium.launch({
    headless:true,
    executablePath:process.env.CHROMIUM_EXECUTABLE_PATH || undefined,
    args:process.env.CHROMIUM_ARGS ? JSON.parse(process.env.CHROMIUM_ARGS) : []
  });
  try {
    const page = await browser.newPage({viewport:{width:1366,height:900}});
    const errors=[];
    page.on('pageerror',e=>errors.push(e.message));
    await page.setContent('<html><body></body></html>');
    await page.addScriptTag({path:path.resolve(__dirname,'../node_modules/.cache/afterglow-browser-motion.js')});
    await page.waitForFunction(()=>!!globalThis.__motionTest,undefined,{timeout:30000});
    const result=await page.evaluate(()=>globalThis.__motionTest);
    console.log(JSON.stringify(result));
    assert.equal(result.styles,19);
    assert.equal(result.frames,532);
    assert.deepEqual(result.errors,[]);
    assert.deepEqual(errors,[]);
  } finally { await browser.close(); }
})().catch(error=>{console.error(error);process.exitCode=1;});
