import { invoke } from "@tauri-apps/api/core";
import { api } from "../api";
import type { LyricDocument, PersistedState } from "../types";
import { ALL_KINETIC_PRO_PRESETS } from "./kineticPro";
import { ALL_MOTION_SYSTEM_IDS } from "./motionSystems";
import { PRESET_DESCRIPTORS } from "./presets";
import { AfterglowStageHost, getActiveStageLoopCount } from "./stageHost";
import { ALL_STYLE_IDS } from "./styles";

const TELUGU_DOC: LyricDocument = {
  title: "Telugu Shaping Sample",
  artist: "Afterglow QA",
  sourceName: "STAGE8_QA",
  timing: "word",
  lines: [
    {
      start: 0,
      text: "నిన్నటి కలలు midnight sky లో మెరుస్తున్నాయి",
      words: [
        { text: "నిన్నటి", start: 0, end: 0.9 },
        { text: "కలలు", start: 0.9, end: 1.8 },
        { text: "midnight", start: 1.8, end: 2.7 },
        { text: "sky", start: 2.7, end: 3.4 },
        { text: "లో", start: 3.4, end: 3.9 },
        { text: "మెరుస్తున్నాయి", start: 3.9, end: 5.2 },
      ],
    },
    {
      start: 5.2,
      text: "అక్షరాల సంగీతం శ్వాసలా ప్రవహిస్తుంది",
      words: [
        { text: "అక్షరాల", start: 5.2, end: 6.4 },
        { text: "సంగీతం", start: 6.4, end: 7.5 },
        { text: "శ్వాసలా", start: 7.5, end: 8.6 },
        { text: "ప్రవహిస్తుంది", start: 8.6, end: 10.2 },
      ],
    },
  ],
};

const LONG_DOC: LyricDocument = {
  title: "Long Multi-Line Sample",
  artist: "Afterglow QA",
  sourceName: "STAGE8_QA",
  timing: "word",
  lines: [
    {
      start: 0,
      text: "every quiet lantern along the midnight harbor fades softly into silver reflection across the water tonight",
      words: "every quiet lantern along the midnight harbor fades softly into silver reflection across the water tonight"
        .split(" ")
        .map((text, i) => ({ text, start: i * 0.35, end: (i + 1) * 0.35 })),
    },
  ],
};

interface CoverageEntry {
  group: string;
  id: string;
  renderedOk: boolean;
  htmlBytes: number;
  hasCanvasDraw: boolean;
  error: string | null;
}

async function setPhase(outDir: string, phase: string): Promise<void> {
  await invoke("write_stage71_phase", { outDir, phase });
}

async function waitForSignal(outDir: string, expected: string, timeoutMs = 15000): Promise<boolean> {
  const deadline = performance.now() + timeoutMs;
  while (performance.now() < deadline) {
    const sig = (await invoke<string>("read_stage71_signal", { outDir })).trim();
    if (sig === expected) return true;
    await new Promise((r) => window.setTimeout(r, 80));
  }
  return false;
}

function makeTile(
  label: string,
  settings: PersistedState,
  doc: LyricDocument,
  pos: number,
  tileW: number,
  tileH: number,
  clock = 3.2,
  isPlaying = true,
  withShader = false,
): { el: HTMLDivElement; entry: Omit<CoverageEntry, "group" | "id">; host: AfterglowStageHost } {
  const card = document.createElement("div");
  card.style.cssText = `position:relative;width:${tileW}px;height:${tileH}px;border-radius:10px;overflow:hidden;background:#0b0e12;border:1px solid rgba(255,255,255,0.1);flex-shrink:0;`;
  const mount = document.createElement("div");
  mount.style.cssText = "position:absolute;inset:0;";
  card.appendChild(mount);

  const badge = document.createElement("div");
  badge.textContent = label;
  badge.style.cssText =
    "position:absolute;left:6px;bottom:5px;z-index:5;padding:2px 6px;border-radius:5px;background:rgba(0,0,0,0.68);color:#e6e8ec;font:600 9px/1.2 'Segoe UI',sans-serif;max-width:calc(100% - 12px);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;";
  card.appendChild(badge);

  const host = new AfterglowStageHost({
    enableWebGL2: withShader,
    compact: true,
    adaptiveDpr: false,
    shaderModeOverride: withShader ? undefined : null,
  });
  host.attachTo(mount);
  host.syncSize(tileW, tileH);

  let renderedOk = false;
  let htmlBytes = 0;
  let hasCanvasDraw = false;
  let error: string | null = null;

  try {
    const res = host.renderFrame({
      settings,
      document: doc,
      positionSecs: pos,
      durationSecs: 36,
      isPlaying,
      isSample: true,
      sourceLabel: "STAGE8",
      trackTitle: doc.title,
      trackArtist: doc.artist,
      artworkDataUrl: null,
      audio: {
        rms: 0.48,
        peak: 0.65,
        bass: 0.56,
        mid: 0.38,
        high: 0.28,
        spectralFlux: 0.2,
        transient: 0.18,
        beatIntensity: 0.42,
        vocalPresence: 0.35,
        isSilent: false,
        isLiveSignal: false,
        spectrum: Array.from({ length: 16 }, (_, i) => 0.15 + 0.55 * Math.abs(Math.sin(i * 0.7 + 0.8))),
      },
      clockSecs: clock,
    });
    htmlBytes = res.html.length;
    hasCanvasDraw = typeof res.drawCanvas === "function";
    renderedOk = htmlBytes > 0 || hasCanvasDraw;
  } catch (err) {
    error = String(err);
  }

  return { el: card, entry: { renderedOk, htmlBytes, hasCanvasDraw, error }, host };
}

function renderSheetChrome(root: HTMLElement, title: string, cols: number): HTMLDivElement {
  root.innerHTML = `<div style="width:100vw;height:100vh;background:#07080a;color:#f4f4f1;padding:12px 16px;box-sizing:border-box;display:flex;flex-direction:column;gap:8px;overflow:hidden;font-family:'Segoe UI',sans-serif">
    <div style="display:flex;justify-content:space-between;align-items:center;border-bottom:1px solid rgba(255,255,255,0.1);padding-bottom:6px">
      <div style="font-size:13px;font-weight:700;letter-spacing:0.06em;color:#baf26b">${title}</div>
      <div style="font:10px monospace;color:rgba(255,255,255,0.55)">AFTERGLOW WINDOWS PORT · STAGE 8 VERIFICATION</div>
    </div>
    <div id="s8-grid" style="flex:1;display:grid;grid-template-columns:repeat(${cols}, 1fr);gap:8px;align-content:start;justify-items:stretch"></div>
  </div>`;
  return document.getElementById("s8-grid") as HTMLDivElement;
}

export async function runStage8Verification(root: HTMLElement, outDir: string): Promise<void> {
  const bootstrap = await api.getBootstrapState();
  const baseSettings: PersistedState = {
    ...bootstrap.settings,
    textColor: "#f4f4f1",
    accentColor: "#baf26b",
    secondaryColor: "#98a2b3",
    textScale: 0.9,
  };
  const sampleDoc = bootstrap.sampleLyrics;
  const coverage: CoverageEntry[] = [];
  const activeHosts: AfterglowStageHost[] = [];
  const clearHosts = () => {
    while (activeHosts.length) activeHosts.pop()?.dispose();
  };

  // --- SHEET 1: ALL 19 VISUAL STYLES ---
  {
    const grid = renderSheetChrome(root, "SHEET 1 / 4 — ALL 19 VISUAL STYLES (StyleID)", 5);
    for (const id of ALL_STYLE_IDS) {
      const s: PersistedState = { ...baseSettings, activeExperience: "Engines", flowLyricsEnabled: false, selectedEngine: "Kinetic", selectedStyle: id };
      const { el, entry, host } = makeTile(id, s, sampleDoc, 10.6, 232, 146);
      el.style.width = "100%";
      grid.appendChild(el);
      activeHosts.push(host);
      coverage.push({ group: "style", id, ...entry });
    }
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    await setPhase(outDir, "capture_sheet1");
    await waitForSignal(outDir, "sheet1_ok");
    clearHosts();
  }

  // --- SHEET 2: ALL 22 VISUAL PRESETS ---
  {
    const grid = renderSheetChrome(root, "SHEET 2 / 4 — ALL 22 VISUAL PRESETS (AnimationPresetID)", 6);
    for (const id of Object.keys(PRESET_DESCRIPTORS)) {
      const s: PersistedState = { ...baseSettings, activeExperience: "Engines", flowLyricsEnabled: false, selectedEngine: "Presets", selectedPreset: id, autoDirectorEnabled: false };
      const { el, entry, host } = makeTile(id, s, sampleDoc, 10.4, 192, 144);
      el.style.width = "100%";
      grid.appendChild(el);
      activeHosts.push(host);
      coverage.push({ group: "preset", id, ...entry });
    }
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    await setPhase(outDir, "capture_sheet2");
    await waitForSignal(outDir, "sheet2_ok");
    clearHosts();
  }

  // --- SHEET 3: ALL 30 MOTION SYSTEMS ---
  {
    const grid = renderSheetChrome(root, "SHEET 3 / 4 — ALL 30 MOTION SYSTEMS (MotionSystemID)", 6);
    for (const id of ALL_MOTION_SYSTEM_IDS) {
      const s: PersistedState = { ...baseSettings, activeExperience: "Engines", flowLyricsEnabled: false, selectedEngine: "Motion 30", selectedMotionSystem: id, autoMotionDirector: false };
      const { el, entry, host } = makeTile(id, s, sampleDoc, 10.5, 192, 118);
      el.style.width = "100%";
      grid.appendChild(el);
      activeHosts.push(host);
      coverage.push({ group: "motion30", id, ...entry });
    }
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    await setPhase(outDir, "capture_sheet3");
    await waitForSignal(outDir, "sheet3_ok");
    clearHosts();
  }

  // --- SHEET 4: ALL 20 KINETIC PRO SYSTEMS ---
  {
    const grid = renderSheetChrome(root, "SHEET 4 / 5 — ALL 20 KINETIC PRO SYSTEMS (KineticTypographyPresetID)", 5);
    for (const id of ALL_KINETIC_PRO_PRESETS) {
      const s: PersistedState = {
        ...baseSettings,
        activeExperience: "Kinetic Pro",
        flowLyricsEnabled: false,
        kineticTypography: { ...(baseSettings.kineticTypography ?? {
          activePreset: id, fontFamily: "SF Pro Rounded", fontSizeScale: 1, fontWeight: "Bold", letterSpacing: 0, wordSpacing: 0.28, animationSpeed: 1, blurIntensity: 1, glowIntensity: 0.75, animationDuration: 0.48, backgroundOpacity: 1, wordHighlightEnabled: true, audioReactivity: 0.85,
        }), activePreset: id },
      };
      const { el, entry, host } = makeTile(id, s, sampleDoc, 10.6, 232, 146);
      el.style.width = "100%";
      grid.appendChild(el);
      activeHosts.push(host);
      coverage.push({ group: "kineticPro", id, ...entry });
    }
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    await setPhase(outDir, "capture_sheet4");
    await waitForSignal(outDir, "sheet4_ok");
    clearHosts();
  }

  // --- SHEET 5: NOTIFICATION FLOW + 5 ENGINES + TELUGU + LONG LYRICS ---
  {
    const grid = renderSheetChrome(root, "SHEET 5 / 5 — NOTIFICATION FLOW · 5 ENGINES · TELUGU & LONG LYRICS", 4);
    const nfBase = {
      cardWidthScale: 0.84, cardHeightScale: 1.0, cornerRadius: 20, cardSpacing: 14,
      visibleCards: 3, glassTransparency: 0.2, backgroundBlur: 14, borderIntensity: 0.55,
      glowIntensity: 0.7, animationSpeed: 1, typographyScale: 0.9, fontFamily: "SF Pro Rounded",
      backgroundStyle: "Ambient Violet", audioReactivity: 0.75,
    };

    const extras: Array<{ group: string; id: string; s: PersistedState; d: LyricDocument; pos: number }> = [
      { group: "notificationFlow", id: "Notification Flow · 3 Cards", s: { ...baseSettings, activeExperience: "Notification Flow", notificationFlow: { ...nfBase, visibleCards: 3, backgroundStyle: "Ambient Violet" } }, d: sampleDoc, pos: 10.6 },
      { group: "notificationFlow", id: "Notification Flow · 5 Cards", s: { ...baseSettings, activeExperience: "Notification Flow", notificationFlow: { ...nfBase, visibleCards: 5, backgroundStyle: "Artwork Glow" } }, d: sampleDoc, pos: 10.6 },
      { group: "engine", id: "Flow Engine (7-line)", s: { ...baseSettings, activeExperience: "Engines", flowLyricsEnabled: true, selectedEngine: "Flow" }, d: sampleDoc, pos: 10.6 },
      { group: "engine", id: "Cinema Engine (5-line)", s: { ...baseSettings, activeExperience: "Engines", flowLyricsEnabled: false, selectedEngine: "Cinema" }, d: sampleDoc, pos: 10.6 },
      { group: "engine", id: "Float Engine (3D depth)", s: { ...baseSettings, activeExperience: "Engines", flowLyricsEnabled: false, selectedEngine: "Float" }, d: sampleDoc, pos: 10.6 },
      { group: "engine", id: "Pulse Engine (shockwave)", s: { ...baseSettings, activeExperience: "Engines", flowLyricsEnabled: false, selectedEngine: "Pulse" }, d: sampleDoc, pos: 10.6 },
      { group: "engine", id: "Minimal Engine (editorial)", s: { ...baseSettings, activeExperience: "Engines", flowLyricsEnabled: false, selectedEngine: "Minimal" }, d: sampleDoc, pos: 10.6 },
      { group: "multilingual", id: "Telugu · Ship", s: { ...baseSettings, activeExperience: "Engines", flowLyricsEnabled: false, selectedEngine: "Kinetic", selectedStyle: "Ship" }, d: TELUGU_DOC, pos: 4.1 },
      { group: "multilingual", id: "Telugu · Codestyle (cluster-safe)", s: { ...baseSettings, activeExperience: "Engines", flowLyricsEnabled: false, selectedEngine: "Kinetic", selectedStyle: "Codestyle" }, d: TELUGU_DOC, pos: 4.1 },
      { group: "multilingual", id: "Telugu · Kinetic Pro Elastic", s: { ...baseSettings, activeExperience: "Kinetic Pro", kineticTypography: { ...(baseSettings.kineticTypography ?? { activePreset: "Elastic Letters", fontFamily: "Kohinoor Telugu", fontSizeScale: 1, fontWeight: "Bold", letterSpacing: 0, wordSpacing: 0.28, animationSpeed: 1, blurIntensity: 1, glowIntensity: 0.75, animationDuration: 0.48, backgroundOpacity: 1, wordHighlightEnabled: true, audioReactivity: 0.85 }), activePreset: "Elastic Letters", fontFamily: "Kohinoor Telugu" } }, d: TELUGU_DOC, pos: 4.1 },
      { group: "multilingual", id: "Telugu · Notification Flow", s: { ...baseSettings, activeExperience: "Notification Flow", notificationFlow: { ...nfBase, fontFamily: "Kohinoor Telugu" } }, d: TELUGU_DOC, pos: 4.1 },
      { group: "edgeCase", id: "Long Multi-Line · Word Slam", s: { ...baseSettings, activeExperience: "Engines", flowLyricsEnabled: false, selectedEngine: "Presets", selectedPreset: "Word Slam" }, d: LONG_DOC, pos: 2.2 },
    ];

    for (const item of extras) {
      const { el, entry, host } = makeTile(item.id, item.s, item.d, item.pos, 290, 200);
      el.style.width = "100%";
      grid.appendChild(el);
      activeHosts.push(host);
      coverage.push({ group: item.group, id: item.id, ...entry });
    }
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    await setPhase(outDir, "capture_sheet5");
    await waitForSignal(outDir, "sheet5_ok");
    clearHosts();
  }

  // --- NOTIFICATION FLOW DISMISS / RESTORE LIFECYCLE CHECK ---
  const nfTestHost = new AfterglowStageHost({ enableWebGL2: false, compact: true });
  const nfInput = {
    settings: { ...baseSettings, activeExperience: "Notification Flow" },
    document: sampleDoc,
    positionSecs: 10.6,
    durationSecs: 36,
    isPlaying: true,
    isSample: true,
    sourceLabel: "STAGE8",
    trackTitle: sampleDoc.title,
    trackArtist: sampleDoc.artist,
    artworkDataUrl: null,
    audio: bootstrap.audio,
    clockSecs: 3.2,
  };
  const beforeDismiss = nfTestHost.renderFrame(nfInput);
  const currentCardCountBefore = (beforeDismiss.html.match(/class="nf-card"/g) ?? []).length;
  nfTestHost.notifLifecycle.dismiss(1);
  nfTestHost.notifLifecycle.dismiss(2);
  nfTestHost.notifLifecycle.dismiss(3);
  const afterDismiss = nfTestHost.renderFrame(nfInput);
  const currentCardCountAfter = (afterDismiss.html.match(/class="nf-card"/g) ?? []).length;
  nfTestHost.notifLifecycle.restoreAll();
  const afterRestore = nfTestHost.renderFrame(nfInput);
  const currentCardCountRestored = (afterRestore.html.match(/class="nf-card"/g) ?? []).length;
  nfTestHost.dispose();

  // --- RESOURCE LEAK & LOOP CLEANUP CHECK ---
  const loopsBefore = getActiveStageLoopCount();
  const leakHost = new AfterglowStageHost({ enableWebGL2: true, adaptiveDpr: true });
  leakHost.attachTo(root);
  leakHost.setRenderProvider(() => nfInput);
  leakHost.startLoop();
  const loopsDuringOpen = getActiveStageLoopCount();
  // Rapidly switch across styles, presets, motion systems, Kinetic Pro
  for (const id of ALL_STYLE_IDS) {
    leakHost.renderFrame({ ...nfInput, settings: { ...baseSettings, activeExperience: "Engines", selectedEngine: "Kinetic", selectedStyle: id } });
  }
  leakHost.dispose();
  const loopsAfterClose = getActiveStageLoopCount();

  // Reopen/close cycle
  const leakHost2 = new AfterglowStageHost({ enableWebGL2: true, adaptiveDpr: true });
  leakHost2.attachTo(root);
  leakHost2.startLoop();
  leakHost2.dispose();
  const loopsAfterReopenClose = getActiveStageLoopCount();

  const report = {
    summary: {
      totalItems: coverage.length,
      passedItems: coverage.filter((c) => c.renderedOk && !c.error).length,
      failedItems: coverage.filter((c) => !c.renderedOk || Boolean(c.error)).length,
      stylesCount: coverage.filter((c) => c.group === "style").length,
      presetsCount: coverage.filter((c) => c.group === "preset").length,
      motion30Count: coverage.filter((c) => c.group === "motion30").length,
      kineticProCount: coverage.filter((c) => c.group === "kineticPro").length,
      notificationFlowCount: coverage.filter((c) => c.group === "notificationFlow").length,
      independentEnginesCount: coverage.filter((c) => c.group === "engine").length,
      multilingualCount: coverage.filter((c) => c.group === "multilingual").length,
      edgeCaseCount: coverage.filter((c) => c.group === "edgeCase").length,
    },
    notificationLifecycle: {
      cardsBeforeDismiss: currentCardCountBefore,
      cardsAfterDismissAllVisible: currentCardCountAfter,
      cardsAfterRestore: currentCardCountRestored,
      restoreButtonShown: afterDismiss.html.includes("data-nf-restore"),
      ok: currentCardCountBefore >= 2 && currentCardCountAfter === 0 && currentCardCountRestored === currentCardCountBefore,
    },
    lifecycleLeakCheck: {
      loopsBefore,
      loopsDuringOpen,
      loopsAfterClose,
      loopsAfterReopenClose,
      noLeakedLoops: loopsAfterClose === loopsBefore && loopsAfterReopenClose === loopsBefore,
    },
    failures: coverage.filter((c) => !c.renderedOk || Boolean(c.error)),
    coverage,
  };

  await setPhase(outDir, "done");
  await invoke("finish_stage7_bench", {
    outDir,
    reportJson: JSON.stringify(report, null, 2),
    reportName: "stage8_verify.json",
  });
}
