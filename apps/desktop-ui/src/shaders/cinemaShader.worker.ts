import { AfterglowWebGL2Engine } from "./webgl2Engine";
import type { CinemaShaderRequest, CinemaShaderResponse } from "./cinemaShaderWorker";

// Type-only import of the protocol keeps the worker independent of DOM code.
const scope = globalThis as unknown as {
  onmessage: ((event: MessageEvent<CinemaShaderRequest>) => void) | null;
  postMessage(message: CinemaShaderResponse): void;
};
let engine: AfterglowWebGL2Engine<OffscreenCanvas> | null = null;
let previousFrameMs = 0;

scope.onmessage = (event) => {
  const message = event.data;
  try {
    if (message.type === "init") {
      engine?.dispose();
      engine = new AfterglowWebGL2Engine(message.canvas, {
        adaptiveDpr: message.adaptiveDpr,
        dprCap: 1,
      });
      const statuses = engine.getCompileStatuses();
      if (!engine.isReady) {
        scope.postMessage({
          type: "failed",
          reason: statuses.find(mode => mode.error)?.error ?? "WebGL2 shader engine unavailable",
          kind: statuses.every(mode => mode.error === "WebGL2 context unavailable")
            ? "context-unavailable" : "shader-compile-error",
        });
        engine.dispose();
        engine = null;
        return;
      }
      scope.postMessage({
        type: "ready",
        compiledModes: statuses.filter(mode => mode.ok).length,
        totalModes: statuses.length,
      });
      return;
    }
    if (!engine || !engine.isReady) throw new Error("Cinema WebGL2 context unavailable");
    const statuses = engine.getCompileStatuses();
    const available = statuses.some(mode => mode.id === message.modeId && mode.ok) ||
      statuses.some(mode => mode.id === 0 && mode.ok);
    if (!available) {
      scope.postMessage({
        type: "frame",
        sequence: message.sequence,
        drawn: false,
        modeId: message.modeId,
      });
      return;
    }
    engine.resizeToDisplay(message.width, message.height);
    engine.setMode(message.modeId);
    engine.setAudioFrame(message.audio);
    engine.setUniforms(message.uniforms);
    engine.renderAt(message.clock, message.modeId, false);
    const now = performance.now();
    if (previousFrameMs > 0) engine.stepAdaptiveDpr(now - previousFrameMs);
    previousFrameMs = now;
    scope.postMessage({
      type: "frame",
      sequence: message.sequence,
      drawn: true,
      modeId: message.modeId,
    });
  } catch (error) {
    scope.postMessage({
      type: "failed",
      reason: String(error).slice(0, 500),
      kind: "worker-render-error",
    });
    engine?.dispose();
    engine = null;
  }
};
