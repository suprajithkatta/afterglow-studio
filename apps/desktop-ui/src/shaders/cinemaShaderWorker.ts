import type { AudioFrame } from "../types";
import type { EngineUniforms } from "./webgl2Engine";

export type ShaderDiagnostic = (stage: string, details: Record<string, unknown>) => void;

export interface CinemaShaderFrame {
  modeId: number;
  clock: number;
  width: number;
  height: number;
  audio: AudioFrame;
  uniforms: EngineUniforms;
}

export type CinemaShaderRequest =
  | { type: "init"; canvas: OffscreenCanvas; adaptiveDpr: boolean }
  | ({ type: "frame"; sequence: number } & CinemaShaderFrame);

export type CinemaShaderResponse =
  | { type: "ready"; compiledModes: number; totalModes: number }
  | { type: "frame"; sequence: number; drawn: boolean; modeId: number }
  | { type: "failed"; reason: string; kind: "context-unavailable" | "shader-compile-error" | "worker-render-error" };

/**
 * Cinema's GPU context and every shader compile/draw live in a dedicated
 * worker. A slow driver cannot block the DOM controls or native close IPC.
 * The 2D/artwork stage remains visible until a real worker frame arrives.
 */
export class CinemaShaderWorker {
  private worker: Worker | null = null;
  private state: "starting" | "ready" | "failed" | "disposed" = "starting";
  private timer: number | null = null;
  private latest: CinemaShaderFrame | null = null;
  private busy = false;
  private sequence = 0;
  private requested = false;
  private firstFrameReported = false;
  private failedMode: number | null = null;
  hasFrame = false;

  constructor(canvas: HTMLCanvasElement, adaptiveDpr: boolean, private report?: ShaderDiagnostic) {
    if (typeof Worker === "undefined" || typeof canvas.transferControlToOffscreen !== "function") {
      this.fail("OffscreenCanvas WebGL worker is not supported", "unsupported");
      return;
    }
    try {
      const worker = new Worker(new URL("./cinemaShader.worker.ts", import.meta.url), { type: "module" });
      this.worker = worker;
      worker.onmessage = (event: MessageEvent<CinemaShaderResponse>) => this.receive(event.data);
      worker.onerror = (event) => {
        event.preventDefault();
        this.fail(event.message || "Cinema shader worker could not load", "worker-load-error");
      };
      worker.onmessageerror = () => this.fail("Cinema shader worker message failed", "worker-message-error");
      const offscreen = canvas.transferControlToOffscreen();
      const init: CinemaShaderRequest = { type: "init", canvas: offscreen, adaptiveDpr };
      worker.postMessage(init, [offscreen]);
      this.report?.("shader-worker-started", {});
      this.armTimeout(10000, "Cinema shader GPU initialization timed out", "gpu-init-timeout");
    } catch (error) {
      this.fail(String(error), "worker-init-error");
    }
  }

  get failed(): boolean { return this.state === "failed"; }

  render(frame: CinemaShaderFrame): void {
    if (this.state === "failed" || this.state === "disposed") return;
    this.requested = true;
    // Coalesce to one latest frame rather than backlog the GPU worker.
    this.latest = frame;
    this.flush();
  }

  pause(): void {
    this.requested = false;
    this.latest = null;
    this.hasFrame = false;
  }

  private flush(): void {
    if (this.state !== "ready" || this.busy || !this.latest || !this.worker) return;
    const frame = this.latest;
    this.latest = null;
    const message: CinemaShaderRequest = { type: "frame", sequence: ++this.sequence, ...frame };
    this.busy = true;
    try {
      this.worker.postMessage(message);
      this.armTimeout(2500, "Cinema shader GPU frame timed out", "gpu-frame-timeout");
    } catch (error) {
      this.fail(String(error), "worker-message-error");
    }
  }

  private receive(message: CinemaShaderResponse): void {
    if (this.state === "failed" || this.state === "disposed") return;
    if (message.type === "failed") {
      this.fail(message.reason, message.kind);
    } else if (message.type === "ready" && this.state === "starting") {
      this.clearTimer();
      this.state = "ready";
      this.report?.("shader-worker-ready", {
        compiledModes: message.compiledModes,
        totalModes: message.totalModes,
      });
      this.flush();
    } else if (message.type === "frame" && message.sequence === this.sequence) {
      this.clearTimer();
      this.busy = false;
      this.hasFrame = message.drawn && this.requested;
      if (message.drawn) {
        this.failedMode = null;
        if (!this.firstFrameReported) {
          this.firstFrameReported = true;
          this.report?.("shader-worker-first-frame", { modeId: message.modeId });
        }
      } else if (this.failedMode !== message.modeId) {
        this.failedMode = message.modeId;
        this.report?.("shader-fallback", { reason: "Shader mode unavailable", kind: "shader-mode-unavailable", modeId: message.modeId });
      }
      this.flush();
    }
  }

  private clearTimer(): void {
    if (this.timer !== null) window.clearTimeout(this.timer);
    this.timer = null;
  }

  private armTimeout(ms: number, reason: string, kind: string): void {
    this.clearTimer();
    this.timer = window.setTimeout(() => this.fail(reason, kind), ms);
  }

  private fail(reason: string, kind: string): void {
    if (this.state === "failed" || this.state === "disposed") return;
    this.state = "failed";
    this.clearTimer();
    this.worker?.terminate();
    this.worker = null;
    this.latest = null;
    this.busy = false;
    this.hasFrame = false;
    this.report?.("shader-fallback", { reason: reason.slice(0, 500), kind });
  }

  dispose(): void {
    if (this.state === "disposed") return;
    this.state = "disposed";
    this.clearTimer();
    this.worker?.terminate();
    this.worker = null;
    this.latest = null;
    this.hasFrame = false;
  }
}
