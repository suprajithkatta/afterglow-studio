const { chromium } = require(process.env.PLAYWRIGHT_MODULE_PATH || 'playwright');
const path = require('node:path');
const assert = require('node:assert/strict');
const fixtures = [
  ['afterglow-artwork-background-test.js', '__artworkResult'],
  ['afterglow-stage-canvas-safety.js', 'stageCanvasSafetyResult'],
  ['afterglow-scene-reconcile-check.js', 'sceneReconcileResult'],
];
(async () => {
  const browser = await chromium.launch({
    headless: true,
    executablePath: process.env.CHROMIUM_EXECUTABLE_PATH || undefined,
    args: process.env.CHROMIUM_ARGS ? JSON.parse(process.env.CHROMIUM_ARGS) : [],
  });
  try {
    for (const [bundle, resultKey] of fixtures) {
      const page = await browser.newPage({ viewport: { width: 1366, height: 900 }, deviceScaleFactor: 2 });
      try {
        const pageErrors = [];
        page.on('pageerror', error => pageErrors.push(error.message));
        await page.setContent('<html><body></body></html>');
        await page.addScriptTag({ path: path.resolve(__dirname, '../node_modules/.cache', bundle) });
        const result = await page.evaluate(key => globalThis[key], resultKey);
        assert.ok(result, resultKey);
        assert.deepEqual(result.errors, [], resultKey);
        assert.deepEqual(pageErrors, []);
        console.log('PASS', resultKey, JSON.stringify(result));
      } finally {
        await page.close();
      }
    }
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
