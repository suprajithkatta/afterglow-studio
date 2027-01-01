// Actual Preferences entrypoint using synthetic Tauri IPC. No external
// requests, real credentials, installer files, or native process launches.
const { chromium } = require(process.env.PLAYWRIGHT_MODULE_PATH || "playwright");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const ui = path.resolve(__dirname, "..");
const bundle = process.env.AFTERGLOW_ENTRY_FIXTURE || path.join(ui, "node_modules", ".cache", "afterglow-entry-fixture.js");
const css = ["tokens", "studio", "windows"].map(f => fs.readFileSync(path.join(ui, "src", "styles", f + ".css"), "utf8")).join("\n");
const counts = (page, command) => page.evaluate(command => window.__entryFixture.commands.filter(c => c === command).length, command);
const primary = page => page.locator("[data-action='update-primary']");
const discard = page => page.locator("[data-action='update-discard']");
const periodic = page => page.locator("[data-action='update-periodic']");
const status = page => page.locator("[data-update-status]");
const body = page => page.locator(".settings-body");
const fixture = (page, expression, arg) => page.evaluate(expression, arg);
const waitLabel = (page, label) => page.waitForFunction(label =>
  document.querySelector("[data-action='update-primary']")?.textContent === label &&
  !document.querySelector("[data-action='update-primary']")?.disabled, label);
const waitIdle = page => waitLabel(page, "Check for updates");
const external = [], errors = [];
async function check(page, result) {
  await primary(page).click();
  await page.waitForFunction(() => window.__entryFixture.updateStatus.phase === "checking");
  await fixture(page, result => window.__entryFixture.finishUpdateCheck(result), result);
  await waitLabel(page, result === "available" ? "Download update" : result === "error" ? "Check again" : "Check for updates");
}
(async () => {
  const browser = await chromium.launch({ headless: true, executablePath: process.env.CHROMIUM_EXECUTABLE_PATH || undefined, args: JSON.parse(process.env.CHROMIUM_ARGS || "[]") });
  try {
    const make = async (options = {}, view = "settings") => {
      const page = await browser.newPage({ viewport: { width: 540, height: 600 } });
      page.on("pageerror", error => errors.push(error.message));
      await page.route("**/*", route => {
        const url = route.request().url();
        if (url.startsWith("http://afterglow.fixture/")) return route.fulfill({ status: 200, contentType: "text/html", body: '<html><body style="margin:0"><div id="app"></div></body></html>' });
        external.push(url); return route.abort();
      });
      await page.addInitScript(options => { window.__entryFixtureOptions = options; }, options);
      await page.goto("http://afterglow.fixture/?view=" + view);
      await page.addStyleTag({ content: css });
      await page.addScriptTag({ path: bundle });
      await page.waitForFunction(() => document.documentElement.dataset.afterglowBoot === "mounted");
      if (view === "settings") await page.waitForFunction(() => window.__entryFixture.commands.includes("get_update_status"));
      return page;
    };
    const p = await make();
    try {
      await waitIdle(p);
      assert.equal(await p.locator("[data-update-version]").textContent(), "Version 0.2.0");
      assert.equal(await periodic(p).isChecked(), false);
      assert.equal(await counts(p, "check_for_updates"), 0, "No implicit network check on Preferences mount");
      assert.equal(await counts(p, "download_available_update"), 0);
      assert.equal(await counts(p, "install_verified_update"), 0);
      assert.equal(await status(p).getAttribute("role"), "status");
      assert.equal(await periodic(p).getAttribute("aria-describedby"), "update-periodic-note");
      await periodic(p).check();
      await p.waitForFunction(() => window.__entryFixture.updateStatus.periodicChecks && !document.querySelector("[data-action='update-periodic']").disabled);
      await fixture(p, () => window.__entryFixture.setUpdateStatus({phase:"available",version:"0.2.1"}));
      await waitLabel(p, "Download update");
      assert.match(await status(p).textContent(), /0\.2\.1/);
      assert.equal(await counts(p, "download_available_update"), 0, "Availability notice may not download");
      assert.equal(await counts(p, "install_verified_update"), 0, "Availability notice may not install");
      await periodic(p).uncheck();
      await p.waitForFunction(() => !window.__entryFixture.updateStatus.periodicChecks && !document.querySelector("[data-action='update-periodic']").disabled);
      await discard(p).click();
      await waitIdle(p);
      console.log("PASS local boot, opt-in periodic preference, availability without download");
      await primary(p).focus();
      await primary(p).press("Enter");
      await p.waitForFunction(() => window.__entryFixture.updateStatus.phase === "checking");
      await primary(p).evaluate(e => e.click());
      assert.equal(await counts(p, "check_for_updates"), 1, "Check must be single-flight");
      await fixture(p, () => window.__entryFixture.finishUpdateCheck("current"));
      await waitIdle(p);
      assert.match(await status(p).textContent(), /up to date/i);
      assert.ok(await primary(p).evaluate(e => document.activeElement === e), "Keyboard focus must return to the update action after checking");
      await check(p, "available");
      assert.equal(await counts(p, "install_verified_update"), 0);
      console.log("PASS explicit check, duplicate click blocked, current/available states");
      await primary(p).click();
      await p.waitForFunction(() => window.__entryFixture.updateStatus.phase === "downloading");
      assert.equal(await p.locator("[data-update-progress]").getAttribute("value"), null, "Unknown size uses indeterminate progress");
      const input = p.locator("[data-cred-input='musixmatch.apiKey']");
      await input.fill("synthetic-draft");
      await input.focus();
      await input.evaluate(e => { e.setSelectionRange(2, 5); window.__updateCredentialInput = e; });
      await fixture(p, () => window.__entryFixture.progressUpdate(3145728, 10485760));
      await p.waitForFunction(() => document.querySelector("[data-update-progress]").value === 3145728);
      assert.equal(await input.inputValue(), "synthetic-draft");
      assert.ok(await input.evaluate(e => e === window.__updateCredentialInput && document.activeElement === e && e.selectionStart === 2 && e.selectionEnd === 5), "Progress must not recreate password input or steal focus");
      assert.match(await p.locator("[data-update-progress]").getAttribute("aria-valuetext"), /3\.0 MB of 10\.0 MB/);
      await discard(p).click();
      await waitIdle(p);
      assert.equal(await counts(p, "discard_update"), 2);
      const stale = await fixture(p, () => ({...window.__entryFixture.updateStatus, revision:1,phase:"downloading"}));
      await fixture(p, stale => window.__entryFixture.staleUpdateStatus(stale), stale);
      await waitIdle(p);
      assert.equal(await p.locator("[data-update-progress-group]").isVisible(), false);
      console.log("PASS progress, stable credential focus, cancel and stale IPC rejection");
      await check(p, "available");
      await primary(p).click();
      await p.waitForFunction(() => window.__entryFixture.updateStatus.phase === "downloading");
      await fixture(p, () => window.__entryFixture.finishUpdateDownload());
      await waitLabel(p, "Install & restart");
      assert.match(await p.locator("[data-update-note]").textContent(), /restart Afterglow/i);
      assert.equal(await counts(p, "install_verified_update"), 0, "Ready event must never install automatically");
      await primary(p).click();
      await p.waitForFunction(() => document.querySelector("[data-update-error]").textContent.includes("unsaved credential"));
      assert.equal(await counts(p, "install_verified_update"), 0, "Do not discard credential draft on restart");
      await input.fill("");
      await primary(p).click();
      await p.waitForFunction(() => window.__entryFixture.commands.filter(c=>c==="install_verified_update").length===1);
      await waitLabel(p, "Install & restart");
      assert.equal(await fixture(p, () => window.__entryFixture.updateStatus.phase), "ready", "Native decline must keep verified candidate");
      await fixture(p, () => window.__entryFixture.confirmUpdateInstall(true));
      await primary(p).click();
      await p.waitForFunction(() => window.__entryFixture.updateStatus.phase === "installing");
      assert.equal(await counts(p, "install_verified_update"), 2);
      assert.equal(await primary(p).isDisabled(), true);
      const actual = await fixture(p, () => window.__entryFixture.updaterArgs);
      for (const r of actual) assert.deepEqual(r.keys, r.command === "set_periodic_update_checks" ? ["enabled"] : [], "Updater arguments must not carry URLs, versions, keys or paths");
      console.log("PASS explicit download, verified-ready, restart consent, draft safety and scoped IPC");
    } finally { await p.close(); }

    for (const reason of ["portable","offline","qa","unconfigured","unsupported","invalidInstall"]) {
      const page = await make({ updateDisabledReason:reason });
      try {
        await page.waitForFunction(() => !document.querySelector("[data-update-status]").textContent.includes("Loading"));
        assert.equal(await primary(page).isDisabled(), true, reason);
        assert.equal(await periodic(page).isDisabled(), true, reason);
        assert.equal(await counts(page,"check_for_updates"),0);
        assert.equal(await counts(page,"download_available_update"),0);
        assert.equal(await counts(page,"install_verified_update"),0);
      } finally { await page.close(); }
    }
    console.log("PASS all six disabled policies fail closed");

    const e = await make();
    try {
      await waitIdle(e);
      // Prefer the local optimistic offline setting over an old native snapshot.
      await periodic(e).check();
      await e.waitForFunction(() => window.__entryFixture.updateStatus.periodicChecks && !document.querySelector("[data-action='update-periodic']").disabled);
      await e.locator("[data-action='offline']").check();
      await e.waitForFunction(() => document.querySelector("[data-update-status]").textContent.includes("Offline-only"));
      assert.equal(await primary(e).isDisabled(), true);
      assert.equal(await counts(e,"check_for_updates"),0);
      // Opt-out remains available in offline mode and makes no network request.
      await periodic(e).uncheck();
      await e.waitForFunction(() => !window.__entryFixture.updateStatus.periodicChecks);
      assert.equal(await counts(e,"check_for_updates"),0);
      await e.locator("[data-action='offline']").uncheck();
      await waitIdle(e);
      await fixture(e, () => window.__entryFixture.setUpdateStatus({phase:"available",version:"<img src=https://synthetic.invalid/secret>"}));
      await waitLabel(e,"Download update");
      assert.equal(await e.locator("[data-update-card] img").count(),0);
      assert.ok(!(await status(e).textContent()).includes("synthetic.invalid"));
      await discard(e).click();
      await waitIdle(e);
      await fixture(e, () => window.__entryFixture.rejectUpdate(true));
      await primary(e).click();
      await e.waitForFunction(() => document.querySelector("[data-update-error]").textContent.includes("Could not check"));
      const visible = await e.locator("[data-update-card]").textContent();
      assert.ok(!visible.includes("SyntheticPerson") && !visible.includes("https://") && !visible.includes("synthetic-secret"), "Raw IPC error must not enter DOM");
      await fixture(e, () => window.__entryFixture.rejectUpdate(false));
      await check(e,"error");
      assert.match(await status(e).textContent(),/connection/i);
      await fixture(e, () => window.__entryFixture.setUpdateStatus({phase:"error",errorCategory:"signature"}));
      assert.match(await status(e).textContent(),/Nothing was installed/);
      console.log("PASS offline transition, malicious display value, IPC and signature errors");
    } finally { await e.close(); }

    // No mutation or status call from ordinary Studio startup.
    const studio = await make({}, "studio");
    try {
      assert.equal(await studio.locator("[data-update-card]").count(),0);
      assert.equal(await counts(studio,"get_update_status"),0);
      assert.equal(await counts(studio,"check_for_updates"),0);
    } finally { await studio.close(); }
    assert.deepEqual(errors,[]);
    assert.deepEqual(external,[]);
    console.log("PASS Preferences-only updater, no page errors or outbound requests");
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
