const { chromium } = require(process.env.PLAYWRIGHT_MODULE_PATH || 'playwright');
const path = require('node:path');
const assert = require('node:assert/strict');

(async () => {
  const browser = await chromium.launch({
    headless: true,
    executablePath: process.env.CHROMIUM_EXECUTABLE_PATH || undefined,
    args: process.env.CHROMIUM_ARGS ? JSON.parse(process.env.CHROMIUM_ARGS) : [],
  });
  // A regressively blocked renderer must fail rather than stall this optional suite forever.
  const watchdog = setTimeout(() => {
    console.error('Preset stress exceeded 120 seconds (possible renderer hang)');
    void browser.close().finally(() => process.exit(1));
    setTimeout(() => process.exit(1), 5000);
  }, 120000);
  try {
    const page = await browser.newPage({viewport:{width:2600,height:1640}});
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    await page.setContent('<html><body></body></html>');
    await page.addScriptTag({path:path.resolve(__dirname,'../node_modules/.cache/afterglow-preset-stress.js')});
    await page.waitForFunction(() => !!globalThis.__presetStress, undefined, {timeout:30000});
    const result = await page.evaluate(() => globalThis.__presetStress);
    console.log(JSON.stringify(result));
    assert.equal(result.stats.presets, 22);
    assert.equal(result.stats.motion, 30);
    assert.equal(result.stats.frames, 972);
    assert.equal(result.results.length, 104);
    assert.deepEqual(result.errors, []);
    assert.deepEqual(errors, []);
    for (const row of result.results) {
      assert.ok(Number.isFinite(row.p95), 'Nonfinite P95: ' + row.name);
      assert.ok(Number.isFinite(row.max), 'Nonfinite maximum: ' + row.name);
    }
  } finally {
    clearTimeout(watchdog);
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
