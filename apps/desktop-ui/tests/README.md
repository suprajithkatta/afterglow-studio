# Afterglow parity regression checks

From `apps/desktop-ui` after `npm ci`:

- `npm run test:parity` checks live/sample separation, timing, and plain-text fallback.
- `npm run build` checks the production frontend.
- `npx --no-install esbuild tests/browser-controls.ts --bundle --platform=browser --format=iife --outfile=node_modules/.cache/afterglow-browser-controls.js` builds the mock Tauri browser-controls fixture.
- `node tests/browser-controls-run.cjs` runs the browser fixture using an available Playwright/Chromium setup. Install Playwright separately in your test environment or set `PLAYWRIGHT_MODULE_PATH` to its module path. An optional `CHROMIUM_EXECUTABLE_PATH` specifies a locally available browser, and `CHROMIUM_ARGS` accepts a JSON array of browser flags.

The fixture exercises the real Studio and Cinema frontends with mock player and window events; it never controls a live music player. These tests do not replace a native Windows runtime check.

The parity tests also check section confidence, automatic preset routing, semantic motion/negation, artwork settings, and monotonic preview timing. The browser controls fixture checks both responsive breakpoints, concurrent settings writes, pointer interactions, scrubber stability, and shared Studio/Cinema/Floating/Overlay preview behavior.

The public Verci styles page (https://www.verci.xyz/#styles) informed the rising Wall, reel-entry Slot Machine, and magnetic dot motions. All rendering code here is original procedural work using Afterglow's existing lyric timeline. The transparent overlay remains click-through; pointer repulsion applies to interactive preview/fullscreen surfaces.

### Cinema GPU worker and CPU fallback

Run `npm run dev -- --host 127.0.0.1 --port 4175` in one terminal and `node tests/browser-cinema-worker-run.cjs` in another, with the same optional Playwright/Chromium environment variables above. This loads the Vite worker module (not an IIFE mock), verifies all ten shader modes render in the worker, then checks that disabling OffscreenCanvas leaves the real Cinema DOM/2D stage and Escape control responsive. Use `AFTERGLOW_QA_URL` for a different localhost port. Native Windows window creation and destruction are still verified separately by the packaged `--fullscreen-verify` check.

### Timed lyric motion and compact/fullscreen layout

Build and run a synthetic word-timed fixture covering 19 styles, 14 timeline positions and both 420×236 Studio and 1280×800 Cinema proportions (532 rendered frames). It checks invalid geometry, empty scenes, motion changes and settled-word clipping for the primary kinetic styles. No external player or audio is used.

`npx --no-install esbuild tests/browser-motion.ts --bundle --platform=browser --format=iife --outfile=node_modules/.cache/afterglow-browser-motion.js`

`node tests/browser-motion-run.cjs`

Use the same optional Playwright/Chromium environment variables as the browser-controls test.

### Scene continuity and smoothness

The reference-informed 19-style revamp keeps stable DOM nodes instead of replacing
the lyric scene every frame, while still resetting at genuine scene/word-key
changes. Run the browser assertions using the same Chromium configuration:

```sh
npx --no-install esbuild tests/scene-dom-reconciler.browser.ts --bundle --platform=browser --format=iife --outfile=tests/.scene-reconcile-check.js
```

Load that bundle in a blank browser page; `window.sceneReconcileResult.errors`
must be empty. The optional `stage-smoothness-run.cjs` compares independently
built baseline and candidate bundles of `stage-smoothness-bench.ts`, with
`SMOOTHNESS_BASELINE_BUNDLE` / `SMOOTHNESS_CANDIDATE_BUNDLE` set to their paths.
It checks stable-scene node retention and equivalent output as well as rendering
and frame-interval measurements. `scene-dom-update-bench.ts` isolates DOM
replacement versus reconciliation on the same synthetic frames; bundle as a
browser IIFE, inject the tokens/studio/windows styles, and call
`window.runDomUpdateBench()`. Browser timings are diagnostic rather than
hardware-independent FPS guarantees.

### Smoothness and canvas safety

Use the same optional Playwright/Chromium variables to exercise stable artwork
(no DOM mutations after setup), the 2D canvas lifecycle, HiDPI resize and
grain ticks, rolling lyric identity, and action/focus correctness:

```sh
npx --no-install esbuild tests/artwork-background.browser.ts --bundle --platform=browser --format=iife --outfile=node_modules/.cache/afterglow-artwork-background-test.js
npx --no-install esbuild tests/stage-canvas-safety.browser.ts --bundle --platform=browser --format=iife --outfile=node_modules/.cache/afterglow-stage-canvas-safety.js
npx --no-install esbuild tests/scene-dom-reconciler.browser.ts --bundle --platform=browser --format=iife --outfile=node_modules/.cache/afterglow-scene-reconcile-check.js
node tests/browser-smoothness-safety-run.cjs
```

Use synthetic lyrics and artwork only. The test checks continuity and rendering
correctness, not a guaranteed display refresh rate.

### All-style frame-cost benchmark

The parity suite includes nine deterministic tests of the interpolated native
clock at simulated 60/120/240Hz, duplicate/jittered packets, seeks, and pauses.
For a browser-level renderer benchmark, compile:

```sh
npx --no-install esbuild tests/allstyles-smoothness-bench.ts --bundle --format=iife --outfile=tests/.allstyles-candidate.js
node tests/allstyles-smoothness-run.cjs
```

For an A/B comparison, compile the same fixture in the baseline checkout and
set `SMOOTHNESS_BASELINE_BUNDLE` to the absolute path of that bundled JS.
Optionally set `SMOOTHNESS_RESULT_FILE` to write JSON results. The fixture
measures attached DOM rendering plus layout for all 19 styles at compact and
fullscreen sizes, with synthetic 60/120Hz timeline steps by default. Set `SMOOTHNESS_RATES=240`
(or `60,120,240`) to additionally test 240Hz timeline increments against a 4.17ms CPU work budget. Headless requestAnimationFrame
gaps are diagnostic only; they do not measure actual Windows hardware FPS.

### Graph reveal order and compact playback packets

Branches and Web attach each offshoot/ring to a support segment that has
already been drawn. The graph fixture uses rapid, irregular and simultaneous
synthetic word onsets, long and short lines, seek/pause, compact and 2560×1600
layouts, and verifies deterministic outgoing fades, actual canvas pixels, and
no premature words.

```sh
npx --no-install esbuild tests/graph-support.browser.ts --bundle --platform=browser --format=iife --outfile=tests/graph-support.js
node tests/graph-support-run.cjs
```

The native 33ms clock ticker now sends only sequence, metadata generation,
position and duration. Artwork and full player metadata are sent only on
complete state changes. Four additional frontend parity cases verify that
stale/mismatched clock packets cannot replace artwork or affect track/seek,
pause and offset state; browser controls exercise all views. The Windows CI
also executes the desktop clock packet serialization regression.

### Constellation, stage recovery, and full control coverage

Constellation now eases each star from the prior live endpoint, preserves the
connecting trail, and crossfades lyric groups/lines over a deterministic
340ms interval. Test exact onsets, seeks, and pause without a real song:

```sh
npx --no-install esbuild tests/constellation.browser.ts --bundle --platform=browser --format=iife --outfile=tests/constellation.js
node tests/constellation-run.cjs
```

A stage-loop/provider error must not permanently stop subsequent frames or
leave newly rendered controls unbound. The injected-fault regression exercises
a synthetic Liquid Morph stage with artwork, grain and particles, recovery,
bounded retries, switching presets and control responsiveness:

```sh
npx --no-install esbuild tests/stage-freeze-recovery.browser.ts --bundle --platform=browser --format=iife --outfile=node_modules/.cache/afterglow-stage-freeze-recovery.js
node tests/stage-freeze-recovery-run.cjs
```

The all-controls fixture uses the complete native catalog with mocked IPC:
all scene entries, engines, presets, motion systems, theme choices, applicable
sliders/toggles, player controls, drawers, preferences, editor, folder, import,
and separate Cinema/Floating/Overlay controls. Use the existing optional
Playwright/Chromium environment variables.

```sh
npx --no-install esbuild tests/all-controls-fixture.ts --bundle --platform=browser --format=iife --outfile=node_modules/.cache/afterglow-all-controls.js
node tests/all-controls-run.cjs
```

The editor/import fixture uses only original synthetic text. User-selected
files create an unsaved draft; saving writes a new manual revision for the
captured live track, never the provider cache. Folder validation checks only
the explicitly entered directory; clearing the setting does not delete any
file. Live media, native tray events and actual display FPS remain separate
from mocked browser controls. Windows CI runs desktop native unit tests and
the existing native fullscreen/input QA.

For renderer stress across all 22 presets and 30 Motion 30 systems at both
900×480 and 2560×1600 with synthetic embedded artwork, ambient particles and
film grain enabled:

```sh
npx --no-install esbuild tests/preset-stress.browser.ts --bundle --platform=browser --format=iife --outfile=node_modules/.cache/afterglow-preset-stress.js
node tests/preset-stress-run.cjs
```

This suite covers 972 renderer frames, malformed numeric sizing, long
synthetic lyric lines, and a bounded watchdog. It does not assert a hardware
FPS threshold.


### Hybrid listening-room / immersive layout and window navigation

The exhaustive controls suite above navigates the actual Library and Tune
drawers (rather than bypassing their visibility or inert state). The
responsive suite reuses its complete synthetic native catalog and checks the
Listening and Immersive views from 820 to 2560 CSS pixels, primary transport
hit targets, keyboard drawer containment and Escape focus restoration,
reachable scene-specific controls, and each renderer's actual selection.

```sh
npx --no-install esbuild tests/all-controls-fixture.ts --bundle --platform=browser --format=iife --outfile=node_modules/.cache/afterglow-all-controls.js
node tests/layout-responsive-run.cjs
```

The focused native-window browser fixture separately checks native command
routing for Cinema, Floating and desktop Overlay, independent of in-app
Immersive mode. Like the other browser fixtures it mocks native IPC and never
launches another real application:

```sh
npx --no-install esbuild tests/native-window-fixture.ts --bundle --platform=browser --format=iife --outfile=node_modules/.cache/afterglow-native-window-controls.js
node tests/native-window-run.cjs
```

These tests complement the full control and hosted Windows native checks.
They do not claim laptop refresh-rate measurements or physical native
pointer behavior from a browser fixture.


### Automatic player and artwork integration

The production-entrypoint fixture installs a synthetic Tauri IPC bridge
before importing the real `src/main.ts`. It verifies bootstrap/reconciliation
races, automatic waiting and later player appearance, explicit disconnect and
disabled restart state, preference filtering, and actual Studio/Cinema/
Floating/Overlay mounting. The artwork fixtures generate only small original
solid-color raster data in memory. They verify palette/contrast mapping,
late-decode rejection, same-art deduplication, invalid/missing artwork cleanup,
fixed-theme and custom-color overrides, and the independent stage matching
control. Rapid mocked window commands and live changes exercise frontend
stage identity only; they are not a native heap-corruption stress test or a
replacement for the Windows native monitoring persistence tests.

```sh
npx --no-install esbuild tests/player-artwork-entry-fixture.ts --bundle --platform=browser --format=iife --loader:.css=empty --outfile=node_modules/.cache/afterglow-entry-fixture.js
node tests/player-artwork-entry-run.cjs
```


### Listening cover and matched Cinema / Native design polish

This browser fixture checks the actual Listening and both in-app/native
Cinema entrypoints with original solid synthetic artwork, matching and fixed
themes, contrast, independent stage opt-in, custom backdrop overrides, stale
palette cleanup, native HUD wake/controls, and unchanged stage identity. It
also measures the four Native Design scenes using their real StageHost with
normal and long synthetic timed lines at eight listening/fullscreen/compact
dimensions, verifies correct word reveal and current card containment,
and ensures the actual compact Overlay/Floating routes retain input safety.

```sh
npx --no-install esbuild tests/player-artwork-entry-fixture.ts --bundle --platform=browser --format=iife --loader:.css=empty --outfile=node_modules/.cache/afterglow-entry-fixture.js
npx --no-install esbuild tests/native-design-geometry.browser.ts --bundle --platform=browser --format=iife --outfile=node_modules/.cache/afterglow-native-design-geometry.js
node tests/cinema-native-polish-run.cjs
```
