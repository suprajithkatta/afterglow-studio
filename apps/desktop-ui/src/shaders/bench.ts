import { invoke } from "@tauri-apps/api/core";
import { api } from "../api";
import type { AudioFrame } from "../types";
import { METAL_SHADER_MODES } from "./metalShaders";
import {
  ADAPTIVE_DPR_CONFIG,
  AfterglowWebGL2Engine,
  NEUTRAL_AUDIO_FRAME,
  type UploadedUniformState,
} from "./webgl2Engine";

interface PixelDiff {
  width: number;
  height: number;
  totalPixels: number;
  changedPixels: number;
  changedPixelPct: number;
  meanAbsDiff: number;
  maxChannelDiff: number;
}

function diffFrames(a: Uint8Array, b: Uint8Array, width: number, height: number): PixelDiff {
  const totalPixels = width * height;
  let changedPixels = 0;
  let sumAbs = 0;
  let maxChannelDiff = 0;
  for (let i = 0; i < a.length; i += 4) {
    const dr = Math.abs(a[i] - b[i]);
    const dg = Math.abs(a[i + 1] - b[i + 1]);
    const db = Math.abs(a[i + 2] - b[i + 2]);
    const dMax = Math.max(dr, dg, db);
    if (dMax > 0) changedPixels++;
    if (dMax > maxChannelDiff) maxChannelDiff = dMax;
    sumAbs += dr + dg + db;
  }
  return {
    width,
    height,
    totalPixels,
    changedPixels,
    changedPixelPct: +((changedPixels / Math.max(1, totalPixels)) * 100).toFixed(3),
    meanAbsDiff: +(sumAbs / Math.max(1, totalPixels * 3)).toFixed(4),
    maxChannelDiff,
  };
}

async function savePng(outDir: string, filename: string, engine: AfterglowWebGL2Engine): Promise<void> {
  const dataUrl = engine.capturePngDataUrl();
  const base64 = dataUrl.split(",")[1] ?? "";
  await invoke("save_stage7_artifact", {
    outDir,
    filename,
    base64Content: base64,
  });
}

async function setPhase(outDir: string, phase: string): Promise<void> {
  await invoke("write_stage71_phase", { outDir, phase });
}

async function waitForSignal(outDir: string, expected: string, timeoutMs: number): Promise<boolean> {
  const deadline = performance.now() + timeoutMs;
  while (performance.now() < deadline) {
    const sig = (await invoke<string>("read_stage71_signal", { outDir })).trim();
    if (sig === expected) return true;
    await new Promise((r) => window.setTimeout(r, 100));
  }
  return false;
}

interface AudioStats {
  samplesReceived: number;
  liveNonSilentSamples: number;
  meanRms: number;
  meanBass: number;
  meanMid: number;
  meanHigh: number;
  meanBeat: number;
  peakRms: number;
  peakBass: number;
  peakMid: number;
  peakHigh: number;
  peakBeat: number;
  peakFrame: AudioFrame;
  peakSpectrumBandIdx: number;
  peakSpectrumBandVal: number;
}

function summarizeAudioFrames(frames: AudioFrame[]): AudioStats {
  if (frames.length === 0) {
    return {
      samplesReceived: 0,
      liveNonSilentSamples: 0,
      meanRms: 0,
      meanBass: 0,
      meanMid: 0,
      meanHigh: 0,
      meanBeat: 0,
      peakRms: 0,
      peakBass: 0,
      peakMid: 0,
      peakHigh: 0,
      peakBeat: 0,
      peakFrame: { ...NEUTRAL_AUDIO_FRAME },
      peakSpectrumBandIdx: 0,
      peakSpectrumBandVal: 0,
    };
  }

  let sRms = 0;
  let sBass = 0;
  let sMid = 0;
  let sHigh = 0;
  let sBeat = 0;
  let pRms = 0;
  let pBass = 0;
  let pMid = 0;
  let pHigh = 0;
  let pBeat = 0;
  let nonSilent = 0;
  let best = frames[0];
  let bestScore = -1;
  let peakBandIdx = 0;
  let peakBandVal = 0;

  for (const f of frames) {
    if (!f.isSilent) nonSilent++;
    sRms += f.rms;
    sBass += f.bass;
    sMid += f.mid;
    sHigh += f.high;
    sBeat += f.beatIntensity;
    if (f.rms > pRms) pRms = f.rms;
    if (f.bass > pBass) pBass = f.bass;
    if (f.mid > pMid) pMid = f.mid;
    if (f.high > pHigh) pHigh = f.high;
    if (f.beatIntensity > pBeat) pBeat = f.beatIntensity;
    const score = f.rms + f.bass * 0.5 + f.mid * 0.5 + f.high * 0.5 + f.beatIntensity * 0.35;
    if (score > bestScore) {
      bestScore = score;
      best = f;
    }
    for (let i = 0; i < f.spectrum.length; i++) {
      if (f.spectrum[i] > peakBandVal) {
        peakBandVal = f.spectrum[i];
        peakBandIdx = i;
      }
    }
  }

  const n = frames.length;
  return {
    samplesReceived: n,
    liveNonSilentSamples: nonSilent,
    meanRms: +(sRms / n).toFixed(4),
    meanBass: +(sBass / n).toFixed(4),
    meanMid: +(sMid / n).toFixed(4),
    meanHigh: +(sHigh / n).toFixed(4),
    meanBeat: +(sBeat / n).toFixed(4),
    peakRms: +pRms.toFixed(4),
    peakBass: +pBass.toFixed(4),
    peakMid: +pMid.toFixed(4),
    peakHigh: +pHigh.toFixed(4),
    peakBeat: +pBeat.toFixed(4),
    peakFrame: best,
    peakSpectrumBandIdx: peakBandIdx,
    peakSpectrumBandVal: +peakBandVal.toFixed(4),
  };
}

function runAdaptiveControllerUnitCheck(): Record<string, unknown> {
  const probeCanvas = document.createElement("canvas");
  probeCanvas.width = 960;
  probeCanvas.height = 540;
  const eng = new AfterglowWebGL2Engine(probeCanvas, { adaptiveDpr: true, dprCap: 1.0 });
  eng.resizeToDisplay(960, 540, true);

  // 1. Single slow frame spike amidst normal frames must NOT trigger scale-down.
  eng.stepAdaptiveDpr(45.0);
  for (let i = 0; i < 29; i++) eng.stepAdaptiveDpr(10.0);
  const scaleAfterSingleSpike = eng.getDprScale();

  // 2. Sustained slow load (>18.5 ms) must step down cleanly: 1.0 -> 0.875 -> 0.75.
  for (let i = 0; i < 120; i++) eng.stepAdaptiveDpr(24.0);
  const scaleAfterSustainedSlow = eng.getDprScale();

  // 3. Deadband (14.5 ms between 11.5 and 18.5 ms) must NOT oscillate.
  const eventsBeforeDeadband = eng.getScaleEvents().length;
  for (let i = 0; i < 120; i++) eng.stepAdaptiveDpr(14.5);
  const scaleAfterDeadband = eng.getDprScale();
  const eventsDuringDeadband = eng.getScaleEvents().length - eventsBeforeDeadband;

  // 4. Sustained fast load (<11.5 ms) must recover cleanly: 0.75 -> 0.875 -> 1.0.
  for (let i = 0; i < 220; i++) eng.stepAdaptiveDpr(8.0);
  const scaleAfterRecovery = eng.getDprScale();

  const events = eng.getScaleEvents();
  eng.dispose();

  return {
    config: ADAPTIVE_DPR_CONFIG,
    scaleAfterSingleSpike,
    singleSpikeIgnored: scaleAfterSingleSpike === 1.0,
    scaleAfterSustainedSlow,
    scaledDownToFloor: scaleAfterSustainedSlow === ADAPTIVE_DPR_CONFIG.minScale,
    scaleAfterDeadband,
    eventsDuringDeadband,
    deadbandNoOscillation: eventsDuringDeadband === 0 && scaleAfterDeadband === scaleAfterSustainedSlow,
    scaleAfterRecovery,
    recoveredToFull: scaleAfterRecovery === ADAPTIVE_DPR_CONFIG.maxScale,
    events,
  };
}

export async function runShaderBench(root: HTMLElement, outDir: string): Promise<void> {
  const params = new URLSearchParams(window.location.search);
  if (params.get("mode") === "71") {
    await runStage71Verification(root, outDir);
    return;
  }

  root.innerHTML = `<div style="position:relative;width:100%;height:100%;background:#000"><canvas id="bench-gl" style="width:960px;height:540px;display:block"></canvas><div id="bench-msg" style="position:fixed;bottom:12px;left:12px;color:#baf26b;font:12px monospace">Initializing WebGL2 shader bench…</div></div>`;
  const canvas = document.getElementById("bench-gl") as HTMLCanvasElement;
  const msg = document.getElementById("bench-msg") as HTMLElement;

  const engine = new AfterglowWebGL2Engine(canvas, {
    preserveDrawingBuffer: true,
    dprCap: 1.0,
  });

  const compileStatuses = engine.getCompileStatuses();
  engine.setAudioFrame({
    rms: 0.55,
    peak: 0.72,
    bass: 0.65,
    mid: 0.45,
    high: 0.35,
    spectralFlux: 0.25,
    transient: 0.3,
    beatIntensity: 0.55,
    vocalPresence: 0.4,
    isSilent: false,
    isLiveSignal: false,
    spectrum: new Array(16).fill(0.35),
  });

  engine.resizeToDisplay(960, 540, false);
  for (const mode of METAL_SHADER_MODES) {
    msg.textContent = `Capturing mode ${mode.id}: ${mode.name}…`;
    engine.renderAt(4.2, mode.id, true);
    await savePng(outDir, `stage7_mode_${mode.id}_${mode.key}.png`, engine);
  }

  const bench960: Record<string, unknown> = {};
  for (const mode of METAL_SHADER_MODES) {
    msg.textContent = `Benchmarking 960x540 mode ${mode.id}: ${mode.name}…`;
    bench960[`${mode.id}_${mode.key}`] = await engine.benchmarkMode(mode.id, 960, 540, 35);
  }

  const heavyIds = [0, 1, 2, 3, 8, 9];
  const bench1080: Record<string, unknown> = {};
  const bench1600: Record<string, unknown> = {};
  for (const id of heavyIds) {
    const m = METAL_SHADER_MODES[id];
    msg.textContent = `Benchmarking 1920x1080 mode ${id}: ${m.name}…`;
    bench1080[`${id}_${m.key}`] = await engine.benchmarkMode(id, 1920, 1080, 24);
    msg.textContent = `Benchmarking 2560x1600 mode ${id}: ${m.name}…`;
    bench1600[`${id}_${m.key}`] = await engine.benchmarkMode(id, 2560, 1600, 18);
  }

  engine.start();
  await new Promise((r) => window.setTimeout(r, 80));
  const contextLoss = await engine.testContextLossCycle(4000);

  const report = {
    vendor: engine.vendor,
    renderer: engine.renderer,
    allCompiledOk: compileStatuses.every((s) => s.ok),
    compileStatuses,
    benchmarks: {
      res_960x540: bench960,
      res_1920x1080: bench1080,
      res_2560x1600: bench1600,
    },
    contextLoss,
  };

  engine.dispose();

  await invoke("finish_stage7_bench", {
    outDir,
    reportJson: JSON.stringify(report, null, 2),
  });
}

async function runStage71Verification(root: HTMLElement, outDir: string): Promise<void> {
  root.innerHTML = `<div style="position:relative;width:100%;height:100%;background:#000"><canvas id="bench-gl" style="width:960px;height:540px;display:block"></canvas><div id="bench-msg" style="position:fixed;bottom:12px;left:12px;color:#baf26b;font:12px monospace">Stage 7.1 verification starting…</div></div>`;
  const canvas = document.getElementById("bench-gl") as HTMLCanvasElement;
  const msg = document.getElementById("bench-msg") as HTMLElement;

  const engine = new AfterglowWebGL2Engine(canvas, {
    preserveDrawingBuffer: true,
    adaptiveDpr: false,
    dprCap: 1.0,
  });

  const compileStatuses = engine.getCompileStatuses();
  engine.resizeToDisplay(960, 540, false);

  // -------------------------------------------------------------------------
  // 1. Real asynchronous WebGL2 context loss & restoration test
  // -------------------------------------------------------------------------
  msg.textContent = "1/3 Verifying async WebGL2 context loss & restoration…";
  engine.setMode(0);
  engine.setAudioFrame(NEUTRAL_AUDIO_FRAME);
  engine.start();
  await new Promise((r) => window.setTimeout(r, 120));
  const contextLoss = await engine.testContextLossCycle(4000);
  engine.stop();
  engine.renderAt(4.2, 0, true);
  await savePng(outDir, "stage71_post_restore_mode0.png", engine);

  // -------------------------------------------------------------------------
  // 2. Adaptive DPR controller determinism + real WebGL2 before/after bench
  // -------------------------------------------------------------------------
  msg.textContent = "2/3 Benchmarking adaptive DPR before/after across resolutions…";
  const adaptiveControllerCheck = runAdaptiveControllerUnitCheck();

  // Verify opt-in default remains false and scale stays 1.0.
  const optInDefaultDisabled = !engine.getRenderMetrics().adaptiveDprEnabled && engine.getDprScale() === 1.0;

  const resolutions: Array<{ label: string; w: number; h: number; frames: number; adaptWarmup: number }> = [
    { label: "960x540", w: 960, h: 540, frames: 30, adaptWarmup: 90 },
    { label: "1920x1080", w: 1920, h: 1080, frames: 24, adaptWarmup: 140 },
    { label: "2560x1600", w: 2560, h: 1600, frames: 20, adaptWarmup: 140 },
  ];

  const primaryComparison: Record<string, unknown> = {};
  for (const id of [0, 1]) {
    const mode = METAL_SHADER_MODES[id];
    const perRes: Record<string, unknown> = {};
    for (const r of resolutions) {
      msg.textContent = `2/3 Mode ${id} (${mode.name}) @ ${r.label} — BEFORE (DPR 1.0)…`;
      engine.setAdaptiveDpr(false);
      engine.resetAdaptiveDpr(1.0, true);
      const before = await engine.benchmarkMode(id, r.w, r.h, r.frames, {
        applyAdaptiveDpr: false,
      });

      msg.textContent = `2/3 Mode ${id} (${mode.name}) @ ${r.label} — AFTER (Adaptive DPR)…`;
      engine.setAdaptiveDpr(true);
      engine.resetAdaptiveDpr(1.0, true);
      const after = await engine.benchmarkMode(id, r.w, r.h, r.frames, {
        applyAdaptiveDpr: true,
        adaptWarmupFrames: r.adaptWarmup,
      });

      perRes[r.label] = { before, after };
    }
    primaryComparison[`${id}_${mode.key}`] = perRes;
  }

  // Real GPU recovery probe: start scaled down at 0.75x on fast Mode 3 @ 960x540 and verify recovery.
  msg.textContent = "2/3 Probing real GPU adaptive DPR recovery on fast mode…";
  engine.setAdaptiveDpr(true);
  engine.resetAdaptiveDpr(0.75, true);
  const recoveryBench = await engine.benchmarkMode(3, 960, 540, 220, {
    applyAdaptiveDpr: true,
    adaptWarmupFrames: 0,
  });

  // High-resolution comparison for modes 2, 3, 8, 9 (confirm fast modes don't needlessly degrade).
  const secondaryComparison: Record<string, unknown> = {};
  for (const id of [2, 3, 8, 9]) {
    const mode = METAL_SHADER_MODES[id];
    const perRes: Record<string, unknown> = {};
    for (const r of resolutions.slice(1)) {
      msg.textContent = `2/3 Mode ${id} (${mode.name}) @ ${r.label} — BEFORE/AFTER…`;
      engine.setAdaptiveDpr(false);
      engine.resetAdaptiveDpr(1.0, true);
      const before = await engine.benchmarkMode(id, r.w, r.h, r.frames, {
        applyAdaptiveDpr: false,
      });
      engine.setAdaptiveDpr(true);
      engine.resetAdaptiveDpr(1.0, true);
      const after = await engine.benchmarkMode(id, r.w, r.h, r.frames, {
        applyAdaptiveDpr: true,
        adaptWarmupFrames: 90,
      });
      perRes[r.label] = { before, after };
    }
    secondaryComparison[`${id}_${mode.key}`] = perRes;
  }

  // Reset to fixed 960x540 1.0x for clean pixel-exact audio comparison.
  engine.setAdaptiveDpr(false);
  engine.resetAdaptiveDpr(1.0, true);
  engine.resizeToDisplay(960, 540, false);

  // -------------------------------------------------------------------------
  // 3. Live WASAPI -> AudioSpectrumAnalyzer -> IPC -> WebGL2 Uniforms -> Pixels
  // -------------------------------------------------------------------------
  msg.textContent = "3/3 Starting real WASAPI loopback capture…";
  const receivedFrames: AudioFrame[] = [];
  let latestRealFrame: AudioFrame = { ...NEUTRAL_AUDIO_FRAME };
  let activeCollector: AudioFrame[] | null = null;
  let lastPublishedHz = 0;

  await api.subscribeAudioStream((pkt) => {
    latestRealFrame = pkt.frame;
    lastPublishedHz = pkt.publishedHz;
    receivedFrames.push(pkt.frame);
    if (activeCollector) activeCollector.push(pkt.frame);
  });

  const startedStatus = await api.startAudioCapture(null);
  await new Promise((r) => window.setTimeout(r, 700));
  const activeAudioStatus = await api.getAudioStatus();

  const FIXED_TIME = 4.2;
  const captureRenderSnapshot = async (
    modeId: number,
    frame: AudioFrame,
    filename: string,
  ): Promise<{ uniforms: UploadedUniformState | null; pixels: Uint8Array }> => {
    engine.setAudioFrame(frame);
    engine.renderAt(FIXED_TIME, modeId, true);
    const pixels = engine.readFrameRgba() ?? new Uint8Array(0);
    await savePng(outDir, filename, engine);
    return { uniforms: engine.getLastUniformState(), pixels };
  };

  // Phase A: Quiet live baseline before playback.
  const baselineFrames: AudioFrame[] = [];
  activeCollector = baselineFrames;
  await new Promise((r) => window.setTimeout(r, 500));
  activeCollector = null;
  const baselineStats = summarizeAudioFrames(baselineFrames);
  const baseM0 = await captureRenderSnapshot(0, baselineStats.peakFrame, "stage71_audio_baseline_mode0.png");
  const baseM3 = await captureRenderSnapshot(3, baselineStats.peakFrame, "stage71_audio_baseline_mode3.png");

  // Phase B: Profile 1 — Real low/bass-heavy pulsed audio played by external host script.
  msg.textContent = "3/3 Waiting for Profile 1 (bass-heavy) real audio playback…";
  const p1Frames: AudioFrame[] = [];
  await setPhase(outDir, "wait_profile1");
  const p1Started = await waitForSignal(outDir, "profile1_playing", 20000);
  if (p1Started) {
    activeCollector = p1Frames;
    await waitForSignal(outDir, "profile1_done", 15000);
    activeCollector = null;
  }
  const p1Stats = summarizeAudioFrames(p1Frames);
  const p1M0 = await captureRenderSnapshot(0, p1Stats.peakFrame, "stage71_audio_profile1_bass_mode0.png");
  const p1M3 = await captureRenderSnapshot(3, p1Stats.peakFrame, "stage71_audio_profile1_bass_mode3.png");

  // Phase C: Profile 2 — Real mid/high harmonic audio played by external host script.
  msg.textContent = "3/3 Waiting for Profile 2 (mid/high) real audio playback…";
  const p2Frames: AudioFrame[] = [];
  await setPhase(outDir, "wait_profile2");
  const p2Started = await waitForSignal(outDir, "profile2_playing", 20000);
  if (p2Started) {
    activeCollector = p2Frames;
    await waitForSignal(outDir, "profile2_done", 15000);
    activeCollector = null;
  }
  const p2Stats = summarizeAudioFrames(p2Frames);
  const p2M0 = await captureRenderSnapshot(0, p2Stats.peakFrame, "stage71_audio_profile2_midhigh_mode0.png");
  const p2M3 = await captureRenderSnapshot(3, p2Stats.peakFrame, "stage71_audio_profile2_midhigh_mode3.png");

  // Phase D: Stop WASAPI capture and verify neutral zero reset + stable visual output.
  msg.textContent = "3/3 Stopping WASAPI capture & verifying neutral reset…";
  await setPhase(outDir, "stopping");
  const stoppedStatus = await api.stopAudioCapture();
  await new Promise((r) => window.setTimeout(r, 400));
  const stopAudioStatus = await api.getAudioStatus();
  const stopFrameSnapshot = { ...latestRealFrame };
  const neutralM0 = await captureRenderSnapshot(0, NEUTRAL_AUDIO_FRAME, "stage71_audio_neutral_ref_mode0.png");
  const stoppedM0 = await captureRenderSnapshot(0, stopFrameSnapshot, "stage71_audio_stopped_mode0.png");
  const stoppedM3 = await captureRenderSnapshot(3, stopFrameSnapshot, "stage71_audio_stopped_mode3.png");
  const neutralM3 = await captureRenderSnapshot(3, NEUTRAL_AUDIO_FRAME, "stage71_audio_neutral_ref_mode3.png");

  const liveAudioReport = {
    startedDeviceName: activeAudioStatus.deviceName ?? stopAudioStatus.deviceName ?? startedStatus.deviceName,
    startedFormat: activeAudioStatus.format ?? startedStatus.format,
    finalCapturing: stopAudioStatus.capturing,
    finalStateLabel: stopAudioStatus.stateLabel,
    stoppedEventCapturing: stoppedStatus.capturing,
    lastPublishedHz,
    totalStreamFramesReceived: receivedFrames.length,
    profile1SignalReceived: p1Started,
    profile2SignalReceived: p2Started,
    baseline: {
      audio: baselineStats,
      uniformsMode0: baseM0.uniforms,
      uniformsMode3: baseM3.uniforms,
    },
    profile1Bass: {
      audio: p1Stats,
      uniformsMode0: p1M0.uniforms,
      uniformsMode3: p1M3.uniforms,
      pixelDiffVsBaselineMode0: diffFrames(baseM0.pixels, p1M0.pixels, 960, 540),
      pixelDiffVsBaselineMode3: diffFrames(baseM3.pixels, p1M3.pixels, 960, 540),
    },
    profile2MidHigh: {
      audio: p2Stats,
      uniformsMode0: p2M0.uniforms,
      uniformsMode3: p2M3.uniforms,
      pixelDiffVsBaselineMode0: diffFrames(baseM0.pixels, p2M0.pixels, 960, 540),
      pixelDiffVsBaselineMode3: diffFrames(baseM3.pixels, p2M3.pixels, 960, 540),
      pixelDiffVsProfile1Mode0: diffFrames(p1M0.pixels, p2M0.pixels, 960, 540),
      pixelDiffVsProfile1Mode3: diffFrames(p1M3.pixels, p2M3.pixels, 960, 540),
    },
    stopped: {
      lastFrameAfterStop: stopFrameSnapshot,
      uniformsMode0: stoppedM0.uniforms,
      uniformsMode3: stoppedM3.uniforms,
      pixelDiffVsNeutralRefMode0: diffFrames(neutralM0.pixels, stoppedM0.pixels, 960, 540),
      pixelDiffVsNeutralRefMode3: diffFrames(neutralM3.pixels, stoppedM3.pixels, 960, 540),
    },
    audioDeviceInfo: {
      framesProcessed: stopAudioStatus.framesProcessed,
      framesPublished: stopAudioStatus.framesPublished,
    },
  };

  const report = {
    vendor: engine.vendor,
    renderer: engine.renderer,
    allCompiledOk: compileStatuses.every((s) => s.ok),
    compileCount: compileStatuses.filter((s) => s.ok).length,
    contextLoss,
    adaptiveDpr: {
      optInDefaultDisabled,
      controllerUnitCheck: adaptiveControllerCheck,
      primaryModes0And1: primaryComparison,
      realGpuRecoveryMode3_960x540: recoveryBench,
      secondaryModes2_3_8_9: secondaryComparison,
    },
    liveAudio: liveAudioReport,
  };

  engine.dispose();
  await setPhase(outDir, "done");

  await invoke("finish_stage7_bench", {
    outDir,
    reportJson: JSON.stringify(report, null, 2),
    reportName: "stage71_verify.json",
  });
}