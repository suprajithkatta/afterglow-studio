import { api } from "../api";
import { AfterglowStageHost } from "../renderers/stageHost";
import { selectLyricPresentation, timedLineIndex } from "../renderers/lyricPresentation";
import { PreviewClock } from "../renderers/previewClock";
import { PlaybackFrameClock } from "../renderers/playbackFrameClock";
import { mergePlaybackTick } from "./playbackEvents";
import { METAL_SHADER_MODES, shaderModeForMotionSystem } from "../shaders/metalShaders";
import type {
  AudioFrame,
  BootstrapState,
  CredentialStatus,
  LiveLyricsState,
  LivePlaybackState,
  LyricDocument,
  LyricLine,
  PersistedState,
  PreviewPlaybackState,
  UpdateStatus,
} from "../types";
import { icons } from "./icons";
import { ViewArtworkTheme, themeIsDark } from "./artworkTheme";
import { validEmbeddedArtwork } from "../renderers/artworkPalette";
import { privateErrorText, privateActionError } from "./privacy";

function applyAudioCssVars(frame: AudioFrame): void {
  const s = document.documentElement.style;
  s.setProperty("--ag-audio-rms", frame.rms.toFixed(3));
  s.setProperty("--ag-audio-bass", frame.bass.toFixed(3));
  s.setProperty("--ag-audio-mid", frame.mid.toFixed(3));
  s.setProperty("--ag-audio-high", frame.high.toFixed(3));
  s.setProperty("--ag-audio-beat", frame.beatIntensity.toFixed(3));
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function findActiveLineIndex(lines: LyricLine[], pos: number): number | null {
  return timedLineIndex(lines, pos);
}

function applyTheme(settings: PersistedState): void {
  document.documentElement.setAttribute("data-theme", settings.appTheme ?? "Midnight");
}

function activeVisualLabel(settings: PersistedState): string {
  const exp = settings.activeExperience ?? "Engines";
  if (exp === "Kinetic Pro") return settings.kineticTypography?.activePreset ?? "Blur Emergence";
  if (exp === "Notification Flow") return "Notification Flow";
  if (settings.flowLyricsEnabled) return "Flow Lyrics";
  const engine = settings.selectedEngine ?? "Kinetic";
  if (engine === "Motion 30") return settings.selectedMotionSystem ?? "3D Perspective Typography";
  if (engine === "Presets") return settings.selectedPreset ?? "Word Slam";
  return settings.selectedStyle;
}

function honestEmptyLyricsLabel(lyrics: LiveLyricsState): string {
  switch (lyrics.status) {
    case "loading":
      return "Searching lyrics providers…";
    case "instrumental":
      return "Instrumental track";
    case "error":
      return lyrics.error ? `Lookup error: ${privateErrorText(lyrics.error)}` : "Lyrics lookup failed";
    case "not_found":
      return "Lyrics unavailable for this track";
    default:
      return "No lyrics loaded";
  }
}

/** Per-monitor transparent, click-through, non-activating overlay window. */
export class OverlayWindow {
  private root: HTMLElement;
  private bootstrap: BootstrapState;
  private settings: PersistedState;
  private artworkTheme = new ViewArtworkTheme(() => {});
  private preview: PreviewPlaybackState;
  private previewClock: PreviewClock;
  private playbackClock: PlaybackFrameClock;
  private livePlayback: LivePlaybackState;
  private liveLyrics: LiveLyricsState;
  private lastPlaybackSeq = 0;
  private audioFrame: AudioFrame;
  private stageHost: AfterglowStageHost;

  constructor(root: HTMLElement, bootstrap: BootstrapState, monitorId: string | null) {
    document.documentElement.classList.add("is-transparent");
    document.body.classList.add("is-transparent");
    this.root = root;
    this.bootstrap = bootstrap;
    this.settings = bootstrap.settings;
    this.preview = bootstrap.preview;
    this.previewClock = new PreviewClock(bootstrap.preview, bootstrap.sampleLoopDurationSecs);
    this.playbackClock = new PlaybackFrameClock(bootstrap.livePlayback);
    this.livePlayback = bootstrap.livePlayback;
    this.lastPlaybackSeq = bootstrap.livePlayback.seq ?? 0;
    this.liveLyrics = bootstrap.liveLyrics;
    this.audioFrame = bootstrap.audio;
    void monitorId;

    this.stageHost = new AfterglowStageHost({
      enableWebGL2: false,
      // Use a software Canvas2D context so a desktop overlay never waits on
      // an eager GPU context while Windows input is in flight.
      workerWebGL2: true,
      transparentBackground: true,
      compact: true,
      onDiagnostic: (stage, details) => {
        const reporter = (globalThis as typeof globalThis & {
          __agNativeFullscreenQaTrace?: (stage: string, details: Record<string, unknown>) => void;
        }).__agNativeFullscreenQaTrace;
        if (typeof reporter === "function") {
          try { reporter(`overlay-${stage}`, details); } catch { /* diagnostic only */ }
        }
      },
    });
    this.stageHost.setRenderProvider(() => this.buildFrameInput());
    this.stageHost.startLoop();
    window.addEventListener("beforeunload", () => { this.artworkTheme.dispose(); this.stageHost.dispose(); });

    applyTheme(this.settings);
    this.refreshArtworkTheme();
    this.render();

    void api.onSettingsChanged((next) => {
      this.settings = next;
      applyTheme(next);
      this.refreshArtworkTheme();
      this.render();
    });
    void api.onPreviewChanged((next) => {
      this.preview = next;
      this.previewClock.set(next);
      if (!this.livePlayback.hasSession) this.render();
    });
    void api.subscribePlaybackEvents((next) => {
      if (next.seq <= this.lastPlaybackSeq) return;
      this.lastPlaybackSeq = next.seq;
      const previous = this.livePlayback;
      this.playbackClock.set(next);
      this.livePlayback = next;
      if (previous.hasSession !== next.hasSession || previous.snapshot?.artworkDataUrl !== next.snapshot?.artworkDataUrl) this.refreshArtworkTheme();
      if (previous.hasSession !== next.hasSession ||
          previous.activeIdentity !== next.activeIdentity ||
          previous.snapshot?.title !== next.snapshot?.title ||
          previous.snapshot?.playerLabel !== next.snapshot?.playerLabel ||
          previous.snapshot?.playbackStatus !== next.snapshot?.playbackStatus) {
        this.render();
      }
    }, (tick) => {
      const next = mergePlaybackTick(this.livePlayback, tick);
      if (!next) return;
      this.lastPlaybackSeq = next.seq;
      this.playbackClock.set(next);
      this.livePlayback = next;
    }).catch(() => console.warn("Playback subscription failed"));
    void api.onLyricsChanged((next) => {
      this.liveLyrics = next;
      this.render();
    });
    void api.onAudioChanged((frame) => {
      this.audioFrame = frame;
      applyAudioCssVars(frame);
    });
  }

  private refreshArtworkTheme(): void {
    this.artworkTheme.update(this.settings, this.livePlayback, themeIsDark(this.settings, this.bootstrap.catalog.themes));
    
  }

  private buildFrameInput() {
    const hasLive = this.livePlayback.hasSession && this.livePlayback.snapshot !== null;
    const snap = this.livePlayback.snapshot;
    const presentation = selectLyricPresentation(this.livePlayback, this.liveLyrics, this.bootstrap.sampleLyrics);
    const doc: LyricDocument = presentation.document;
    return {
      presentationMode: presentation.mode,
      presentationMessage: presentation.message,
      settings: this.artworkTheme.stageSettings(this.settings),
      document: doc,
      positionSecs: hasLive ? this.playbackClock.position() : this.previewClock.position(),
      durationSecs: hasLive ? Math.max(1, this.livePlayback.durationSecs) : this.bootstrap.sampleLoopDurationSecs,
      isPlaying: hasLive ? this.livePlayback.isPlaying : this.preview.playing,
      isSample: !hasLive,
      sourceLabel: hasLive ? (snap?.playerLabel ?? "LIVE") : "SAMPLE",
      trackTitle: hasLive ? (snap?.title ?? doc.title) : doc.title,
      trackArtist: hasLive ? (snap?.artist ?? doc.artist) : doc.artist,
      trackKey: hasLive ? (snap?.sessionIdentity ?? doc.title) : doc.title,
      trackGenre: hasLive ? snap?.genres.join(" ") : undefined,
      artworkDataUrl: null,
      audio: this.audioFrame,
    };
  }

  private render(): void {
    const opacity = Math.max(0.2, Math.min(1.0, this.settings.overlayOpacity ?? 1.0));
    const badgeText =
      this.livePlayback.hasSession && this.livePlayback.snapshot
        ? `${this.livePlayback.snapshot.playerLabel} · ${this.livePlayback.snapshot.title} · ${this.livePlayback.snapshot.playbackStatus}`
        : `${activeVisualLabel(this.settings)} · ${this.preview.playing ? "SAMPLE PREVIEW" : "SAMPLE PREVIEW · IDLE"}`;

    let shell = this.root.querySelector<HTMLElement>(".overlay-root");
    if (!shell) {
      this.root.innerHTML = `
        <div class="overlay-root">
          <div class="overlay-card">
            <div class="overlay-stage-mount"></div>
            <div class="overlay-badge"></div>
          </div>
        </div>
      `;
      shell = this.root.querySelector<HTMLElement>(".overlay-root");
      const mount = this.root.querySelector<HTMLElement>(".overlay-stage-mount");
      if (mount) this.stageHost.attachTo(mount);
    }
    if (shell && shell.style.opacity !== String(opacity)) shell.style.opacity = String(opacity);
    const badge = shell?.querySelector<HTMLElement>(".overlay-badge");
    if (badge && badge.textContent !== badgeText) badge.textContent = badgeText;
  }
}

/** Borderless, draggable, always-on-top floating mini-player (460x176, min 300x112). */
export class FloatingWindow {
  private root: HTMLElement;
  private bootstrap: BootstrapState;
  private settings: PersistedState;
  private artworkTheme = new ViewArtworkTheme(() => this.applyFloatingArtwork());
  private preview: PreviewPlaybackState;
  private previewClock: PreviewClock;
  private playbackClock: PlaybackFrameClock;
  private livePlayback: LivePlaybackState;
  private liveLyrics: LiveLyricsState;
  private lastPlaybackSeq = 0;
  private closing = false;
  private previewTimer: number | null = null;

  constructor(root: HTMLElement, bootstrap: BootstrapState) {
    document.documentElement.classList.add("is-transparent");
    document.body.classList.add("is-transparent");
    this.root = root;
    this.bootstrap = bootstrap;
    this.settings = bootstrap.settings;
    this.preview = bootstrap.preview;
    this.previewClock = new PreviewClock(bootstrap.preview, bootstrap.sampleLoopDurationSecs);
    this.playbackClock = new PlaybackFrameClock(bootstrap.livePlayback);
    this.livePlayback = bootstrap.livePlayback;
    this.lastPlaybackSeq = bootstrap.livePlayback.seq ?? 0;
    this.liveLyrics = bootstrap.liveLyrics;

    applyTheme(this.settings);
    this.refreshArtworkTheme();
    // Keep the native drag handle and close button attached throughout playback.
    // A lyric update must never detach the element receiving mouse input.
    this.root.innerHTML = `
      <div class="floating-root">
        <div class="floating-card">
          <img class="floating-art-bg" alt="" hidden />
          <span class="floating-drag-handle" data-tauri-drag-region title="Drag floating lyrics" aria-hidden="true"></span>
          <button class="floating-close" data-action="close" title="Close floating lyrics" aria-label="Close floating lyrics">${icons.close(10)}</button>
          <div class="floating-content">
            <div class="floating-lyric"></div>
            <div class="floating-meta"><span class="floating-dot"></span><span data-floating-meta></span></div>
          </div>
        </div>
      </div>
    `;
    this.applyFloatingArtwork();
    this.root.querySelector<HTMLButtonElement>("[data-action='close']")?.addEventListener("click", () => this.requestClose());
    window.addEventListener("keydown", (event) => {
      if (event.key === "Escape") this.requestClose();
    });
    this.render();

    void api.onSettingsChanged((next) => {
      this.settings = next;
      applyTheme(next);
      this.refreshArtworkTheme();
      this.render();
    });
    void api.onPreviewChanged((next) => {
      this.preview = next;
      this.previewClock.set(next);
      if (!this.livePlayback.hasSession) this.render();
      this.refreshPreviewLoop();
    });
    void api.subscribePlaybackEvents((next) => {
      if (next.seq <= this.lastPlaybackSeq) return;
      this.lastPlaybackSeq = next.seq;
      const previous = this.livePlayback;
      this.playbackClock.set(next);
      this.livePlayback = next;
      if (previous.hasSession !== next.hasSession || previous.snapshot?.artworkDataUrl !== next.snapshot?.artworkDataUrl) this.refreshArtworkTheme();
      this.refreshPreviewLoop();
      if (!next.isPlaying || previous.hasSession !== next.hasSession ||
          previous.activeIdentity !== next.activeIdentity || previous.isPlaying !== next.isPlaying ||
          previous.error !== next.error || previous.snapshot?.title !== next.snapshot?.title ||
          previous.snapshot?.artist !== next.snapshot?.artist ||
          previous.snapshot?.artworkDataUrl !== next.snapshot?.artworkDataUrl) this.render();
    }, (tick) => {
      const next = mergePlaybackTick(this.livePlayback, tick);
      if (!next) return;
      this.lastPlaybackSeq = next.seq;
      this.playbackClock.set(next);
      this.livePlayback = next;
    }).catch(() => console.warn("Playback subscription failed"));
    void api.onLyricsChanged((next) => {
      this.liveLyrics = next;
      this.render();
    });
    void api.onAudioChanged(applyAudioCssVars);
    this.refreshPreviewLoop();
    window.addEventListener("beforeunload", () => {
      this.artworkTheme.dispose();
      if (this.previewTimer !== null) window.clearInterval(this.previewTimer);
    });
  }

  private refreshArtworkTheme(): void {
    this.artworkTheme.update(this.settings, this.livePlayback, themeIsDark(this.settings, this.bootstrap.catalog.themes));
    this.applyFloatingArtwork();
  }

  private applyFloatingArtwork(): void {
    const derived = this.artworkTheme.stageSettings(this.settings);
    const lyric = this.root.querySelector<HTMLElement>(".floating-lyric");
    const dot = this.root.querySelector<HTMLElement>(".floating-dot");
    if (lyric) lyric.style.color = derived !== this.settings ? derived.textColor : "";
    if (dot) dot.style.backgroundColor = derived !== this.settings ? derived.accentColor : "";
  }

  private refreshPreviewLoop(): void {
    const playing = this.livePlayback.hasSession ? this.livePlayback.isPlaying : this.preview.playing;
    if (!playing) {
      if (this.previewTimer !== null) window.clearInterval(this.previewTimer);
      this.previewTimer = null;
      return;
    }
    if (this.previewTimer !== null) return;
    this.previewTimer = window.setInterval(() => this.render(), 50);
  }

  private requestClose(): void {
    if (this.closing) return;
    this.closing = true;
    void api.closeFloatingWindow().catch(() => { this.closing = false; });
  }

  private render(): void {
    let lyricText = "";
    let metaText = "";
    let artworkUrl: string | null = null;

    if (this.livePlayback.hasSession && this.livePlayback.snapshot) {
      const snap = this.livePlayback.snapshot;
      if (validEmbeddedArtwork(snap.artworkDataUrl)) {
        artworkUrl = snap.artworkDataUrl;
      }
      const presentation = selectLyricPresentation(this.livePlayback, this.liveLyrics, this.bootstrap.sampleLyrics);
      if (presentation.mode === "timed") {
        const idx = findActiveLineIndex(presentation.document.lines, this.playbackClock.position());
        lyricText = idx === null ? "" : presentation.document.lines[idx]?.text ?? "";
      } else if (presentation.mode === "plain") {
        lyricText = presentation.document.lines[0]?.text ?? presentation.message;
      } else {
        lyricText = presentation.message || honestEmptyLyricsLabel(this.liveLyrics);
      }
      metaText = `${snap.title} · ${snap.artist || snap.playerLabel}${presentation.mode === "plain" ? " · Unsynchronized" : ""}`;
    } else {
      const lines = this.bootstrap.sampleLyrics.lines;
      const idx = findActiveLineIndex(lines, this.previewClock.position());
      lyricText = idx === null ? "" : lines[idx]?.text ?? "";
      metaText = `${this.bootstrap.sampleLyrics.title} · ${this.bootstrap.sampleLyrics.artist} (Sample Preview)`;
    }

    const lyric = this.root.querySelector<HTMLElement>(".floating-lyric");
    if (lyric && lyric.textContent !== lyricText) lyric.textContent = lyricText;
    const meta = this.root.querySelector<HTMLElement>("[data-floating-meta]");
    if (meta && meta.textContent !== metaText) meta.textContent = metaText;
    const artwork = this.root.querySelector<HTMLImageElement>(".floating-art-bg");
    if (artwork) {
      if (artworkUrl && artwork.getAttribute("src") !== artworkUrl) artwork.src = artworkUrl;
      if (!artworkUrl && artwork.hasAttribute("src")) artwork.removeAttribute("src");
      if (artwork.hidden !== !artworkUrl) artwork.hidden = !artworkUrl;
    }
  }
}

/** Fullscreen / cinema visualizer powered by unified AfterglowStageHost + WebGL2. */
export class CinemaWindow {
  private root: HTMLElement;
  private bootstrap: BootstrapState;
  private settings: PersistedState;
  private artworkTheme = new ViewArtworkTheme(() => this.applyCinemaArtwork());
  private preview: PreviewPlaybackState;
  private previewClock: PreviewClock;
  private playbackClock: PlaybackFrameClock;
  private livePlayback: LivePlaybackState;
  private liveLyrics: LiveLyricsState;
  private lastPlaybackSeq = 0;
  private audioFrame: AudioFrame;
  private stageHost: AfterglowStageHost | null = null;
  private stageInitTimer: number | null = null;
  private shaderModeId = 0;
  private shaderManuallySelected = false;
  private shaderBackendStatus = "CPU";
  private shaderBackendDetail = "Reference-style CPU backdrop. Shader optionally enables GPU effects.";
  private hudVisible = true;
  private controlError: string | null = null;
  private controlPending = false;
  private closing = false;
  private closeTimer: number | null = null;
  private hideTimer: number | null = null;


  constructor(root: HTMLElement, bootstrap: BootstrapState) {
    this.root = root;
    this.bootstrap = bootstrap;
    this.settings = bootstrap.settings;
    this.preview = { ...bootstrap.preview };
    this.previewClock = new PreviewClock(bootstrap.preview, bootstrap.sampleLoopDurationSecs);
    this.playbackClock = new PlaybackFrameClock(bootstrap.livePlayback);
    this.livePlayback = bootstrap.livePlayback;
    this.lastPlaybackSeq = bootstrap.livePlayback.seq ?? 0;
    this.liveLyrics = bootstrap.liveLyrics;
    this.audioFrame = bootstrap.audio;

    const mapped = shaderModeForMotionSystem(this.settings.selectedMotionSystem ?? "");
    this.shaderModeId = mapped ?? 0;

    this.reportDiagnostic("constructor-start");
    // Mount the native view's DOM and controls before allocating any canvas or
    // GPU context. The Canvas2D stage starts on a separate browser task.
    applyTheme(this.settings);
    this.refreshArtworkTheme();
    this.render();
    this.reportDiagnostic("dom-mounted");
    this.scheduleHudHide();

    window.addEventListener("mousemove", () => this.showHud());
    window.addEventListener("keydown", (ev) => void this.onKeyDown(ev).catch(err => this.reportControlError(err)));
    window.addEventListener("beforeunload", () => {
      this.artworkTheme.dispose();
      if (this.closeTimer !== null) window.clearTimeout(this.closeTimer);
      this.cancelStageInitialization();
      this.stageHost?.dispose();
    });
    void api.onCinemaCloseError((error) => {
      if (this.closeTimer !== null) window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
      this.resumeAfterCloseError(error);
    });

    void api.onSettingsChanged((next) => {
      this.settings = next;
      const autoMode = shaderModeForMotionSystem(next.selectedMotionSystem ?? "");
      if (!this.shaderManuallySelected && autoMode !== null) this.shaderModeId = autoMode;
      applyTheme(next);
      this.refreshArtworkTheme();
      this.render();
    });
    void api.onPreviewChanged((next) => {
      const wasPlaying = this.preview.playing;
      this.preview = { ...next };
      this.previewClock.set(next);
      if (!this.livePlayback.hasSession) {
        if (next.playing !== wasPlaying) this.render();
      }
    });
    void api.subscribePlaybackEvents((next) => {
      if (next.seq <= this.lastPlaybackSeq) return;
      this.lastPlaybackSeq = next.seq;
      const previous = this.livePlayback;
      this.playbackClock.set(next);
      this.livePlayback = next;
      if (previous.hasSession !== next.hasSession || previous.snapshot?.artworkDataUrl !== next.snapshot?.artworkDataUrl) this.refreshArtworkTheme();
      if (previous.hasSession !== next.hasSession ||
          previous.activeIdentity !== next.activeIdentity ||
          previous.isPlaying !== next.isPlaying ||
          previous.error !== next.error ||
          previous.snapshot?.title !== next.snapshot?.title ||
          previous.snapshot?.playbackStatus !== next.snapshot?.playbackStatus) {
        this.render();
      }
    }, (tick) => {
      const next = mergePlaybackTick(this.livePlayback, tick);
      if (!next) return;
      this.lastPlaybackSeq = next.seq;
      this.playbackClock.set(next);
      this.livePlayback = next;
    }).catch(() => console.warn("Playback subscription failed"));
    void api.onLyricsChanged((next) => {
      this.liveLyrics = next;
      this.render();
    });
    void api.onAudioChanged((frame) => {
      this.audioFrame = frame;
      applyAudioCssVars(frame);
    });
    this.reportDiagnostic("controls-installed");
    this.scheduleStageInitialization();
  }

  private refreshArtworkTheme(): void {
    this.artworkTheme.update(this.settings, this.livePlayback, themeIsDark(this.settings, this.bootstrap.catalog.themes));
    this.applyCinemaArtwork();
  }

  private applyCinemaArtwork(): void {
    this.artworkTheme.applyShell(this.root.querySelector<HTMLElement>(".cinema-root"));
  }

  private reportDiagnostic(stage: string, details: Record<string, unknown> = {}): void {
    switch (stage) {
      case "shader-not-requested":
        this.shaderBackendStatus = "CPU";
        this.shaderBackendDetail = "Reference-style CPU/album-art backdrop. Shader optionally enables GPU effects.";
        break;
      case "shader-worker-started":
        this.shaderBackendStatus = "GPU loading";
        this.shaderBackendDetail = "Preparing the optional GPU shader. Lyrics and controls continue on the CPU.";
        break;
      case "shader-worker-ready":
        this.shaderBackendStatus = "GPU ready";
        this.shaderBackendDetail = `Compiled ${details.compiledModes ?? "?"}/${details.totalModes ?? "?"} shader modes.`;
        break;
      case "shader-worker-first-frame":
        this.shaderBackendStatus = "GPU";
        break;
      case "shader-fallback":
        this.shaderBackendStatus = "CPU fallback";
        this.shaderBackendDetail = String(details.reason ?? "GPU shader unavailable").slice(0, 500);
        break;
    }
    const header = this.root.querySelector<HTMLElement>("[data-cinema-shader-status]");
    if (header) {
      header.textContent = this.shaderHeading();
      header.title = this.shaderBackendDetail;
    }
    const reporter = (globalThis as typeof globalThis & {
      __agNativeFullscreenQaTrace?: (stage: string, details: Record<string, unknown>) => void;
    }).__agNativeFullscreenQaTrace;
    if (typeof reporter === "function") {
      try { reporter(`cinema-${stage}`, details); } catch { /* diagnostic only */ }
    }
  }

  private cancelStageInitialization(): void {
    if (this.stageInitTimer !== null) window.clearTimeout(this.stageInitTimer);
    this.stageInitTimer = null;
  }

  private scheduleStageInitialization(): void {
    if (this.closing || this.stageHost || this.stageInitTimer !== null) return;
    this.stageInitTimer = window.setTimeout(() => {
      this.stageInitTimer = null;
      if (this.closing) return;
      this.reportDiagnostic("stage-host-start");
      try {
        this.stageHost = new AfterglowStageHost({
          enableWebGL2: true,
          fullscreen: true,
          adaptiveDpr: true,
          workerWebGL2: true,
          shaderModeOverride: this.shaderManuallySelected ? this.shaderModeId : undefined,
          onDiagnostic: (stage, details) => this.reportDiagnostic(stage, details),
        });
        this.stageHost.setRenderProvider(() => this.buildFrameInput());
        const cinemaEl = this.root.querySelector<HTMLElement>(".cinema-root");
        if (cinemaEl) this.stageHost.attachTo(cinemaEl);
        this.stageHost.startLoop();
      } catch (error) {
        this.reportDiagnostic("stage-init-error", { reason: privateErrorText(error) });
        this.reportControlError(error);
      }
    }, 0);
  }

  private resumeAfterCloseError(error: unknown): void {
    this.closing = false;
    if (this.stageHost) this.stageHost.startLoop();
    else this.scheduleStageInitialization();
    this.reportControlError(error);
  }

  private buildFrameInput() {
    const hasLive = this.livePlayback.hasSession && this.livePlayback.snapshot !== null;
    const snap = this.livePlayback.snapshot;
    const presentation = selectLyricPresentation(this.livePlayback, this.liveLyrics, this.bootstrap.sampleLyrics);
    const doc: LyricDocument = presentation.document;
    return {
      presentationMode: presentation.mode,
      presentationMessage: presentation.message,
      settings: this.artworkTheme.stageSettings(this.settings),
      document: doc,
      positionSecs: hasLive ? this.playbackClock.position() : this.previewClock.position(),
      durationSecs: hasLive ? Math.max(1, this.livePlayback.durationSecs) : this.bootstrap.sampleLoopDurationSecs,
      isPlaying: hasLive ? this.livePlayback.isPlaying : this.preview.playing,
      isSample: !hasLive,
      sourceLabel: hasLive ? (snap?.playerLabel ?? "LIVE") : "SAMPLE",
      trackTitle: hasLive ? (snap?.title ?? doc.title) : doc.title,
      trackArtist: hasLive ? (snap?.artist ?? doc.artist) : doc.artist,
      trackKey: hasLive ? (snap?.sessionIdentity ?? doc.title) : doc.title,
      trackGenre: hasLive ? snap?.genres.join(" ") : undefined,
      artworkDataUrl: hasLive ? (snap?.artworkDataUrl ?? null) : null,
      audio: this.audioFrame,
    };
  }

  private shaderHeading(): string {
    const desc = METAL_SHADER_MODES[this.shaderModeId] ?? METAL_SHADER_MODES[0];
    const selection = this.shaderManuallySelected ? `${desc.id}: ${desc.name}` : "AUTO";
    return `AFTERGLOW CINEMA · ${activeVisualLabel(this.settings)} · SHADER ${selection} · ${this.shaderBackendStatus}`;
  }

  private cycleShader(delta: number): void {
    // Include Auto in the existing shader cycle so the user can return to the
    // CPU/reference backdrop (or an automatically selected GPU motion system).
    const slots = METAL_SHADER_MODES.length + 1;
    const current = this.shaderManuallySelected ? this.shaderModeId + 1 : 0;
    const next = (current + delta + slots) % slots;
    this.shaderManuallySelected = next !== 0;
    if (this.shaderManuallySelected) {
      this.shaderModeId = next - 1;
      this.stageHost?.setShaderOverride(this.shaderModeId);
    } else {
      this.shaderModeId = shaderModeForMotionSystem(this.settings.selectedMotionSystem ?? "") ?? 0;
      this.shaderBackendStatus = "CPU";
      this.shaderBackendDetail = "Automatic reference-style backdrop.";
      this.stageHost?.setShaderOverride(undefined);
    }
  }

  private showHud(): void {
    this.hudVisible = true;
    this.root.querySelector(".cinema-top-bar")?.classList.remove("is-hidden");
    this.root.querySelector(".cinema-hud")?.classList.remove("is-hidden");
    this.scheduleHudHide();
  }

  private scheduleHudHide(): void {
    if (this.hideTimer !== null) window.clearTimeout(this.hideTimer);
    this.hideTimer = window.setTimeout(() => {
      this.hudVisible = false;
      this.root.querySelector(".cinema-top-bar")?.classList.add("is-hidden");
      this.root.querySelector(".cinema-hud")?.classList.add("is-hidden");
    }, 3200);
  }

  private reportControlError(error: unknown): void {
    this.controlError = privateErrorText(error);
    this.showHud();
    this.render();
  }

  private async runControl(action: () => Promise<void>): Promise<void> {
    if (this.controlPending || this.closing) return;
    this.controlPending = true;
    this.controlError = null;
    try { await action(); }
    catch (error) { if (!this.closing) this.reportControlError(error); }
    finally { this.controlPending = false; }
  }

  private async togglePlayback(): Promise<void> {
    await this.runControl(async () => {
      if (this.livePlayback.hasSession) {
        await api.playerPlayPause();
      } else {
        this.preview = await api.updatePreviewState({
          playing: !this.preview.playing,
          positionSecs: this.previewClock.position(),
        });
        this.previewClock.set(this.preview);
        this.render();
      }
    });
  }

  private async cycleVisual(delta: number): Promise<void> {
    await this.runControl(async () => {
      this.settings = await api.cycleActiveVisual(delta);
      this.refreshArtworkTheme();
      this.render();
    });
  }

  private async closeCinema(): Promise<void> {
    // Escape and Exit must remain available during an in-flight media command.
    // A separate guard prevents repeated close requests without trapping the user
    // behind a slow or rejected player operation.
    if (this.closing) return;
    this.closing = true;
    this.controlError = null;
    this.cancelStageInitialization();
    // Stop queued rendering and release the async GPU worker before native
    // WebView2 teardown. The DOM controls stay alive until destruction, and
    // the same CPU/GPU stage can restart if close fails.
    this.stageHost?.prepareForClose();
    try {
      await api.closeCinemaWindow();
      if (this.closing) {
        this.closeTimer = window.setTimeout(() => {
          this.closeTimer = null;
          this.resumeAfterCloseError("Cinema window is still open. Press Escape or Exit to retry.");
        }, 10000);
      }
    } catch (error) {
      this.resumeAfterCloseError(error);
    }
  }

  private async onKeyDown(ev: KeyboardEvent): Promise<void> {
    this.showHud();
    if (ev.repeat && ev.code === "Space") return;
    switch (ev.code) {
      case "Escape":
        ev.preventDefault();
        await this.closeCinema();
        break;
      case "KeyS":
        ev.preventDefault();
        this.cycleShader(ev.shiftKey ? -1 : 1);
        this.render();
        break;
      case "Space": {
        ev.preventDefault();
        await this.togglePlayback();
        break;
      }
      case "ArrowLeft":
        ev.preventDefault();
        await this.cycleVisual(-1);
        break;
      case "ArrowRight":
        ev.preventDefault();
        await this.cycleVisual(1);
        break;
      case "KeyA":
        if ((this.settings.selectedEngine ?? "Kinetic") === "Presets") {
          ev.preventDefault();
          this.settings = await api.saveSettings({
            ...this.settings,
            autoDirectorEnabled: !this.settings.autoDirectorEnabled,
          });
          this.refreshArtworkTheme();
          this.render();
        }
        break;
    }
  }

  private render(): void {
    if (this.closing) return;
    const hudCls = this.hudVisible ? "" : "is-hidden";
    const rightStatus = this.controlError ?? (this.livePlayback.error ? privateErrorText(this.livePlayback.error) : null) ?? (
      this.livePlayback.hasSession && this.livePlayback.snapshot
        ? `${this.livePlayback.snapshot.title} · ${this.livePlayback.snapshot.playbackStatus}`
        : this.preview.playing
          ? "SAMPLE PREVIEW · PLAYING"
          : "SAMPLE PREVIEW · PAUSED");
    const isPlaying = this.livePlayback.hasSession
      ? this.livePlayback.isPlaying
      : this.preview.playing;

    let cinemaEl = this.root.querySelector<HTMLElement>(".cinema-root");
    if (cinemaEl) {
      const top = cinemaEl.querySelector<HTMLElement>(".cinema-top-bar");
      const hud = cinemaEl.querySelector<HTMLElement>(".cinema-hud");
      top?.classList.toggle("is-hidden", !this.hudVisible);
      hud?.classList.toggle("is-hidden", !this.hudVisible);
      const header = cinemaEl.querySelector<HTMLElement>("[data-cinema-shader-status]");
      if (header) { header.textContent = this.shaderHeading(); header.title = this.shaderBackendDetail; }
      const status = cinemaEl.querySelector<HTMLElement>("[data-cinema-playback-status]");
      if (status && status.textContent !== rightStatus) status.textContent = rightStatus;
      const shaderLabel = cinemaEl.querySelector<HTMLElement>("[data-cinema-shader-label]");
      if (shaderLabel) shaderLabel.textContent = `S Shader (${this.shaderManuallySelected ? `${this.shaderModeId}/9` : "Auto"})`;
      const engineLabel = cinemaEl.querySelector<HTMLElement>("[data-cinema-engine-label]");
      if (engineLabel) engineLabel.textContent = `← / → Cycle ${this.settings.selectedEngine ?? "Style"}`;
      const toggle = cinemaEl.querySelector<HTMLElement>("[data-action='toggle']");
      if (toggle) toggle.textContent = isPlaying ? "Pause" : "Play";
      return;
    }
    this.root.innerHTML = `
      <div class="cinema-root" tabindex="0">
        <div class="cinema-top-bar ${hudCls}">
          <span data-cinema-shader-status title="${escapeHtml(this.shaderBackendDetail)}">${escapeHtml(this.shaderHeading())}</span>
          <span data-cinema-playback-status>${escapeHtml(rightStatus)}</span>
        </div>
        <div class="cinema-hud ${hudCls}">
          <span class="cinema-pill">Esc Exit</span>
          <span class="cinema-pill">Space Play / Pause</span>
          <span class="cinema-pill" data-cinema-shader-label>S Shader (${this.shaderManuallySelected ? `${this.shaderModeId}/9` : "Auto"})</span>
          <span class="cinema-pill" data-cinema-engine-label>← / → Cycle ${escapeHtml(this.settings.selectedEngine ?? "Style")}</span>
          <button class="cinema-btn" data-action="prev">← Prev</button>
          <button class="cinema-btn" data-action="shader" title="Cycle optional GPU shaders and Auto">Shader</button>
          <button class="cinema-btn" data-action="toggle">${isPlaying ? "Pause" : "Play"}</button>
          <button class="cinema-btn" data-action="next">Next →</button>
          <button class="cinema-btn" data-action="exit">Exit</button>
        </div>
      </div>
    `;
    cinemaEl = this.root.querySelector<HTMLElement>(".cinema-root");
    this.applyCinemaArtwork();
    if (cinemaEl && this.stageHost) {
      this.stageHost.attachTo(cinemaEl);
      this.stageHost.renderFrame(this.buildFrameInput());
    }
    this.root.querySelector("[data-action='prev']")?.addEventListener("click", () => {
      void this.cycleVisual(-1);
    });
    this.root.querySelector("[data-action='shader']")?.addEventListener("click", () => {
      this.cycleShader(1);
      this.render();
    });
    this.root.querySelector("[data-action='next']")?.addEventListener("click", () => {
      void this.cycleVisual(1);
    });
    this.root.querySelector("[data-action='toggle']")?.addEventListener("click", () => {
      void this.togglePlayback();
    });
    this.root.querySelector("[data-action='exit']")?.addEventListener("click", () => {
      void this.closeCinema();
    });
  }
}

// Treat version strings and error categories as untrusted display data. The
// native updater verifies the actual signed version; UI never renders URLs or
// raw response bodies, and accepts only a short SemVer-shaped label here.
function updateVersionLabel(value: string | null | undefined): string | null {
  return typeof value === "string" && value.length <= 64 &&
    /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/.test(value) ? value : null;
}
function updateSizeLabel(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 MB";
  return (bytes / (1024 * 1024)).toFixed(1) + " MB";
}
function updateDisabledMessage(reason: UpdateStatus["disabledReason"]): string {
  switch (reason) {
    case "offline": return "Updates are paused while Offline-only mode is enabled.";
    case "portable":
    case "invalidInstall": return "Updates require an installed Windows setup. Portable copies must be updated manually.";
    case "qa": return "Updates are disabled in the test environment.";
    case "unsupported": return "In-app updates are unavailable on this platform.";
    case "unconfigured": return "This build is not connected to a signed update channel.";
    default: return "In-app updates are unavailable in this build.";
  }
}
function updateErrorMessage(category: UpdateStatus["errorCategory"]): string {
  switch (category) {
    case "network": return "Could not reach the update service. Check your connection and try again.";
    case "manifest":
    case "version":
    case "signature": return "The update could not be verified. Nothing was installed.";
    case "size": return "The update package exceeded its size limit. Nothing was installed.";
    case "installation": return "The installer could not start. Try again or use the trusted Windows setup.";
    case "preference": return "Could not save the automatic-check preference. Try again.";
    case "confirmation": return "The update was not confirmed.";
    case "busy": return "An update operation is already in progress.";
    default: return "The update could not be completed. Try checking again.";
  }
}

/** Dedicated 540x600 Preferences window synchronized with Studio and Overlays. */
export class SettingsWindow {
  private root: HTMLElement;
  private bootstrap: BootstrapState;
  private settings: PersistedState;
  private confirmedSettings: PersistedState;
  private settingsWriteTail: Promise<void> = Promise.resolve();
  private pendingWrites = 0;
  private interactionPointer: number | null = null;
  private releaseInteractionTimer: number | null = null;
  private deferredRender = false;
  private actionError = "";
  private credentials: CredentialStatus = { musixmatchConfigured: false, ciderConfigured: false };
  private pendingCredentialWrites = 0;
  private updateStatus: UpdateStatus | null = null;
  private updateStatusUnavailable = false;
  private updateRequestPending = false;
  private updateDiscardPending = false;
  private updateError = "";
  private updateUnlisten: (() => void) | null = null;
  private updateDisposed = false;

  constructor(root: HTMLElement, bootstrap: BootstrapState) {
    this.root = root;
    this.bootstrap = bootstrap;
    this.settings = bootstrap.settings;
    this.confirmedSettings = bootstrap.settings;
    // IPC-driven settings/display/credential events can arrive while a
    // pointer is down. Keep that exact control alive until click/change.
    this.root.addEventListener("pointerdown", event => {
      if (!(event.target as Element | null)?.closest("button,input,select,label")) return;
      if (this.releaseInteractionTimer !== null) window.clearTimeout(this.releaseInteractionTimer);
      this.interactionPointer = event.pointerId;
    }, true);
    const release = (event: PointerEvent) => {
      if (event.pointerId !== this.interactionPointer) return;
      this.releaseInteractionTimer = window.setTimeout(() => {
        this.interactionPointer = null;
        this.releaseInteractionTimer = null;
        if (this.deferredRender) this.render();
      }, 0);
    };
    window.addEventListener("pointerup", release, true);
    window.addEventListener("pointercancel", release, true);
    window.addEventListener("blur", () => {
      if (this.releaseInteractionTimer !== null) window.clearTimeout(this.releaseInteractionTimer);
      this.interactionPointer = null;
      this.releaseInteractionTimer = null;
      if (this.deferredRender) this.render();
    });
    applyTheme(this.settings);
    this.render();

    // Subscribe before the local snapshot, so a background availability
    // notification or progress event cannot be lost during Preferences boot.
    void this.initializeUpdateCard();
    window.addEventListener("beforeunload", () => {
      this.updateDisposed = true;
      this.updateUnlisten?.();
      this.updateUnlisten = null;
    }, { once: true });

    void api.getCredentialStatus().then((status) => {
      this.credentials = status;
      this.render();
    }).catch(error => this.reportActionError("Credential status", error));
    void api.onDisplayChanged(() => {
      void api.getDisplays().then((displays) => {
        this.bootstrap.displays = displays;
        this.render();
      }).catch(error => this.reportActionError("Display settings", error));
    }).catch(error => this.reportActionError("Display subscription", error));
    void api.onSettingsChanged((next) => {
      if (this.pendingWrites > 0) return;
      this.confirmedSettings = next;
      this.settings = next;
      applyTheme(next);
      this.render();
    }).catch(error => this.reportActionError("Settings subscription", error));
  }

  private async initializeUpdateCard(): Promise<void> {
    try {
      const unlisten = await api.onUpdateStatus(status => this.acceptUpdateStatus(status));
      if (this.updateDisposed) { unlisten(); return; }
      this.updateUnlisten = unlisten;
    } catch {
      // Local status and manual operations remain useful if events cannot
      // subscribe; never display IPC implementation details or raw errors.
    }
    await this.refreshLocalUpdateStatus();
  }

  private async refreshLocalUpdateStatus(): Promise<void> {
    if (this.updateDisposed) return;
    try {
      this.acceptUpdateStatus(await api.getUpdateStatus());
    } catch {
      if (!this.updateStatus) this.updateStatusUnavailable = true;
      this.refreshUpdateCard();
    }
  }

  private acceptUpdateStatus(status: UpdateStatus): void {
    if (this.updateDisposed || !Number.isSafeInteger(status.revision) || status.revision < 0 ||
        (this.updateStatus !== null && status.revision < this.updateStatus.revision)) return;
    this.updateStatus = status;
    this.updateStatusUnavailable = false;
    this.refreshUpdateCard();
  }

  private async runUpdateRequest(request: () => Promise<UpdateStatus>, failure: string): Promise<void> {
    if (this.updateRequestPending || this.updateDiscardPending || this.updateDisposed) return;
    const focused = document.activeElement instanceof HTMLElement && document.activeElement.closest("[data-update-card]")
      ? document.activeElement.getAttribute("data-action") : null;
    this.updateRequestPending = true;
    this.updateError = "";
    this.refreshUpdateCard();
    try {
      this.acceptUpdateStatus(await request());
    } catch {
      // The native status uses categorical errors, and IPC exceptions may
      // contain URLs or paths. Never echo an arbitrary exception.
      this.updateError = failure;
      await this.refreshLocalUpdateStatus();
    } finally {
      this.updateRequestPending = false;
      this.refreshUpdateCard();
      this.restoreUpdateFocus(focused);
    }
  }

  private restoreUpdateFocus(action: string | null): void {
    // Disabled buttons can lose focus while a request is pending. Restore
    // focus only if it was an update control and the user has not moved to
    // another control in the meantime.
    if (!action || !["update-primary", "update-discard", "update-periodic"].includes(action) || this.updateDisposed ||
        (document.activeElement !== document.body && document.activeElement !== null)) return;
    const card = this.root.querySelector<HTMLElement>("[data-update-card]");
    const prior = card?.querySelector<HTMLElement>("[data-action='" + action + "']");
    const fallback = card?.querySelector<HTMLElement>("[data-action='update-primary']");
    const target = prior && !prior.hidden && !(prior as HTMLButtonElement).disabled ? prior : fallback;
    if (target && !target.hidden && !(target as HTMLButtonElement).disabled) target.focus({ preventScroll: true });
  }

  private async discardAvailableUpdate(): Promise<void> {
    const phase = this.updateStatus?.phase;
    if (this.updateDisposed || this.updateDiscardPending || this.settings.offlineOnlyMode ||
        !["available", "ready", "downloading"].includes(phase ?? "") ||
        (this.updateRequestPending && phase !== "downloading")) return;
    const focused = document.activeElement instanceof HTMLElement && document.activeElement.closest("[data-update-card]")
      ? document.activeElement.getAttribute("data-action") : null;
    this.updateDiscardPending = true;
    this.updateError = "";
    this.refreshUpdateCard();
    try {
      this.acceptUpdateStatus(await api.discardUpdate());
    } catch {
      this.updateError = "Could not discard the update. Try again.";
      await this.refreshLocalUpdateStatus();
    } finally {
      this.updateDiscardPending = false;
      this.refreshUpdateCard();
      this.restoreUpdateFocus(focused);
    }
  }

  private async primaryUpdateAction(): Promise<void> {
    const phase = this.updateStatus?.phase;
    if (this.settings.offlineOnlyMode || this.pendingWrites > 0 || this.pendingCredentialWrites > 0) return;
    if (!phase && this.updateStatusUnavailable) {
      this.updateStatusUnavailable = false;
      this.refreshUpdateCard();
      await this.refreshLocalUpdateStatus(); // local snapshot only
    } else if (phase === "idle" || phase === "current" || phase === "error") {
      await this.runUpdateRequest(() => api.checkForUpdates(), "Could not check for updates. Try again.");
    } else if (phase === "available") {
      // Explicit Download click; the native backend owns consent and signature verification.
      await this.runUpdateRequest(() => api.downloadAvailableUpdate(), "Could not download the update. Nothing was installed.");
    } else if (phase === "ready") {
      // Restart would lose an unsaved credential draft. Inspect emptiness
      // only; the draft is never added to an update request or log.
      if (Array.from(this.root.querySelectorAll<HTMLInputElement>("[data-cred-input]")).some(input => input.value.length > 0)) {
        this.updateError = "Save or clear unsaved credential fields before restarting.";
        this.refreshUpdateCard();
        return;
      }
      // The native Windows dialog presents the exact version and a separate
      // confirmation. The updater cannot launch the installer via this UI
      // unless the user approves that restart.
      await this.runUpdateRequest(() => api.installVerifiedUpdate(), "Could not start the installer. Try again.");
    }
  }

  /** Update only the stable Updates card on native progress events. Do not
   * replace the Preferences DOM, scroll position, focus or credential inputs. */
  private refreshUpdateCard(): void {
    if (this.updateDisposed) return;
    const card = this.root.querySelector<HTMLElement>("[data-update-card]");
    if (!card) return;
    const status = this.updateStatus;
    const offline = this.settings.offlineOnlyMode === true;
    const phase = offline ? "disabled" : status?.phase;
    const currentVersion = updateVersionLabel(status?.currentVersion);
    const version = updateVersionLabel(status?.version);
    const busy = phase === "checking" || phase === "downloading" || phase === "installing";
    const pending = this.updateRequestPending || this.updateDiscardPending || this.pendingWrites > 0 || this.pendingCredentialWrites > 0;
    const setText = (selector: string, text: string) => {
      const el = card.querySelector<HTMLElement>(selector);
      if (el && el.textContent !== text) el.textContent = text;
    };
    setText("[data-update-version]", currentVersion ? "Version " + currentVersion : "Installed version unavailable");
    let heading = "Loading update status…", note = "", primary = "Check for updates";
    let showDiscard = false;
    let primaryEnabled = false;
    switch (phase) {
      case "disabled":
        heading = updateDisabledMessage(offline ? "offline" : status?.disabledReason);
        break;
      case "idle":
        heading = "Check for a newer signed release.";
        primaryEnabled = true;
        break;
      case "checking":
        heading = "Checking for updates…";
        primary = "Checking…";
        break;
      case "current":
        heading = "You're up to date.";
        primaryEnabled = true;
        break;
      case "available":
        heading = version ? "Version " + version + " is available." : "An update is available.";
        note = "Download and verify the update without closing Afterglow.";
        primary = "Download update";
        primaryEnabled = true;
        showDiscard = true;
        break;
      case "downloading":
        heading = "Downloading and verifying update…";
        primary = "Downloading…";
        showDiscard = true;
        break;
      case "ready":
        heading = version ? "Version " + version + " is verified and ready." : "The update is verified and ready.";
        note = "Installing will close and restart Afterglow. Save any open lyric edits first. You can install later.";
        primary = "Install & restart";
        primaryEnabled = true;
        showDiscard = true;
        break;
      case "installing":
        heading = "Starting the installer…";
        note = "Afterglow will close and restart when installation completes.";
        primary = "Starting installer…";
        break;
      case "error":
        heading = updateErrorMessage(status?.errorCategory);
        primary = "Check again";
        primaryEnabled = true;
        break;
      default:
        if (this.updateStatusUnavailable) {
          heading = "Update status is unavailable.";
          primary = "Retry status";
          primaryEnabled = true;
        }
        break;
    }
    setText("[data-update-status]", heading);
    setText("[data-update-note]", note);
    const noteEl = card.querySelector<HTMLElement>("[data-update-note]");
    if (noteEl) noteEl.hidden = !note;
    const progress = card.querySelector<HTMLProgressElement>("[data-update-progress]");
    const progressGroup = card.querySelector<HTMLElement>("[data-update-progress-group]");
    if (progressGroup) progressGroup.hidden = phase !== "downloading";
    if (progress && phase === "downloading") {
      const received = Math.max(0, Number.isFinite(status?.receivedBytes) ? status!.receivedBytes : 0);
      const total = typeof status?.totalBytes === "number" && Number.isFinite(status.totalBytes) && status.totalBytes > 0 ? status.totalBytes : 0;
      if (total > 0) {
        progress.max = total;
        progress.value = Math.min(total, received);
      } else {
        progress.removeAttribute("value"); // indeterminate progress
      }
      const progressText = updateSizeLabel(received) + (total ? " of " + updateSizeLabel(total) : " downloaded");
      setText("[data-update-progress-text]", progressText);
      progress.setAttribute("aria-valuetext", progressText);
    }
    const primaryButton = card.querySelector<HTMLButtonElement>("[data-action='update-primary']");
    if (primaryButton) {
      if (primaryButton.textContent !== primary) primaryButton.textContent = primary;
      primaryButton.disabled = !primaryEnabled || pending || busy;
    }
    const discard = card.querySelector<HTMLButtonElement>("[data-action='update-discard']");
    if (discard) {
      discard.hidden = !showDiscard;
      discard.disabled = this.updateDiscardPending || (this.updateRequestPending && phase !== "downloading");
      const label = phase === "downloading" ? "Cancel download" : "Discard update";
      if (discard.textContent !== label) discard.textContent = label;
    }
    const periodic = card.querySelector<HTMLInputElement>("[data-action='update-periodic']");
    if (periodic) {
      periodic.checked = status?.periodicChecks ?? false;
      // Opting out never initiates network access, including while offline
      // or an automatic check is running. Enabling requires eligible idle state.
      periodic.disabled = !status || pending || (!status.periodicChecks && (phase === "disabled" || busy));
    }
    setText("[data-update-error]", this.updateError);
    const error = card.querySelector<HTMLElement>("[data-update-error]");
    if (error) error.hidden = !this.updateError;
  }

  private reportActionError(action: string, error: unknown): void {
    this.actionError = privateActionError(action, error);
    this.render();
  }

  private queueSettingsWrite(action: string, write: () => Promise<PersistedState>): Promise<void> {
    this.actionError = "";
    this.pendingWrites++;
    this.refreshUpdateCard();
    const task = this.settingsWriteTail.catch(() => {}).then(async () => {
      try {
        this.confirmedSettings = await write();
        this.actionError = "";
      } catch (error) {
        this.actionError = privateActionError(action, error);
      } finally {
        this.pendingWrites--;
        if (this.pendingWrites === 0) {
          this.settings = this.confirmedSettings;
          applyTheme(this.settings);
          this.render();
        }
      }
    });
    this.settingsWriteTail = task;
    return task;
  }

  private async patch(partial: Partial<PersistedState>): Promise<void> {
    this.settings = { ...this.settings, ...partial };
    const task = this.queueSettingsWrite("Save preferences", () => api.saveSettings({ ...this.confirmedSettings, ...partial }));
    applyTheme(this.settings);
    this.render();
    await task;
  }

  private render(): void {
    if (this.interactionPointer !== null) {
      this.deferredRender = true;
      return;
    }
    this.deferredRender = false;
    const scrollTop = this.root.querySelector<HTMLElement>(".settings-body")?.scrollTop ?? 0;
    const activeUpdateControl = document.activeElement instanceof HTMLElement &&
      document.activeElement.closest("[data-update-card]") ?
      document.activeElement.getAttribute("data-action") : null;
    // Preserve unsaved credential typing across unrelated window/settings
    // updates. Values exist only in the live password control, never storage.
    const typedCredentials = Array.from(this.root.querySelectorAll<HTMLInputElement>("[data-cred-input]"))
      .map(input => ({ account: input.dataset.credInput, value: input.value,
        focused: document.activeElement === input, start: input.selectionStart, end: input.selectionEnd }));
    const { settings, bootstrap } = this;
    const themeOptions = bootstrap.catalog.themes
      .map(
        (t) =>
          `<option value="${escapeHtml(t.id)}" ${(settings.appTheme ?? "Midnight") === t.id ? "selected" : ""}>${escapeHtml(t.id)}</option>`,
      )
      .join("");
    const placementOptions = bootstrap.catalog.overlayPlacements
      .map(
        (p) =>
          `<option value="${escapeHtml(p)}" ${(settings.overlayPlacement ?? "Bottom") === p ? "selected" : ""}>${escapeHtml(p)}</option>`,
      )
      .join("");
    const opacity = settings.overlayOpacity ?? 1.0;

    const displaysHtml = bootstrap.displays
      .map((d) => {
        const checked =
          settings.displayIDs.length === 0 ? d.isPrimary : settings.displayIDs.includes(d.id);
        return `
          <label class="display-item">
            <span>
              <input type="checkbox" data-display-id="${escapeHtml(d.id)}" ${checked ? "checked" : ""} />
              ${escapeHtml(d.name)} ${d.isPrimary ? "(Primary)" : ""}
            </span>
            <span class="display-meta">${d.physicalWidth}×${d.physicalHeight} @ ${Math.round(d.scaleFactor * 100)}%</span>
          </label>
        `;
      })
      .join("");

    this.root.innerHTML = `
      <div class="settings-root">
        <div class="settings-header">
          <div>
            <div class="settings-title">Preferences</div>
            <div class="settings-sub">Backed by <code>afterglow-core::PersistedState</code> · changes sync live across all windows</div>
          </div>
          <button class="icon-circle" data-action="close" title="Close Preferences">${icons.close(12)}</button>
        </div>

        <div class="settings-body">
          <div class="settings-group">
            <div class="settings-group-title">Appearance</div>
            <label class="toggle-row">
              <span>Studio Theme</span>
              <select class="inspector-select" style="width:190px" data-action="theme">${themeOptions}</select>
            </label>
            <label class="toggle-row">
              <span>Text scale (${(settings.textScale ?? 1).toFixed(2)}×)</span>
              <input type="range" min="0.7" max="1.6" step="0.05" value="${settings.textScale ?? 1}" style="width:160px;accent-color:var(--ag-accent)" data-action="text-scale" />
            </label>
          </div>

          <section class="settings-group settings-updates" data-update-card aria-labelledby="updates-heading">
            <div class="settings-group-title" id="updates-heading">Updates</div>
            <div class="update-version" data-update-version>Installed version unavailable</div>
            <div class="update-status" data-update-status role="status" aria-live="polite" aria-atomic="true">Loading update status…</div>
            <div class="helper-note" data-update-note hidden></div>
            <div class="update-progress-group" data-update-progress-group hidden>
              <progress data-update-progress aria-label="Update download progress"></progress>
              <span class="helper-note" data-update-progress-text></span>
            </div>
            <div class="update-actions">
              <button type="button" class="accent-btn" data-action="update-primary" disabled>Check for updates</button>
              <button type="button" class="accent-btn is-secondary" data-action="update-discard" hidden>Discard update</button>
            </div>
            <label class="toggle-row update-periodic-row">
              <span>Check for updates automatically</span>
              <input type="checkbox" data-action="update-periodic" aria-describedby="update-periodic-note" disabled />
            </label>
            <div id="update-periodic-note" class="helper-note">Shows availability in Preferences. Updates are never downloaded or installed automatically.</div>
            <div data-update-error class="helper-note update-error" role="alert" hidden></div>
          </section>

          <div class="settings-group">
            <div class="settings-group-title">Lyrics Overlay</div>
            <label class="toggle-row">
              <span>Enable unlocked overlay</span>
              <input type="checkbox" ${settings.overlayEnabled ? "checked" : ""} data-action="overlay-enabled" />
            </label>
            <label class="toggle-row">
              <span>Always on top</span>
              <input type="checkbox" ${settings.overlayAlwaysOnTop !== false ? "checked" : ""} data-action="overlay-top" />
            </label>
            <label class="toggle-row">
              <span>Placement</span>
              <select class="inspector-select" style="width:160px" data-action="placement">${placementOptions}</select>
            </label>
            <label class="toggle-row">
              <span data-opacity-label>Opacity (${Math.round(opacity * 100)}%)</span>
              <input type="range" min="0.2" max="1.0" step="0.05" value="${opacity}" style="width:160px;accent-color:var(--ag-accent)" data-action="overlay-opacity" />
            </label>
            <div class="settings-group-title" style="margin-top:4px">Displays</div>
            <div class="display-list">${displaysHtml || `<div class="helper-note">No displays detected.</div>`}</div>
          </div>

          <div class="settings-group">
            <div class="settings-group-title">Lyrics Providers</div>
            <label class="toggle-row">
              <span>Enable LRCLIB</span>
              <input type="checkbox" ${settings.lrclibEnabled !== false ? "checked" : ""} data-action="lrclib" />
            </label>
            <label class="toggle-row">
              <span>Enable Lyrics.ovh</span>
              <input type="checkbox" ${settings.lyricsOvhEnabled !== false ? "checked" : ""} data-action="ovh" />
            </label>
            <label class="toggle-row">
              <span>ISRC enrichment (MusicBrainz)</span>
              <input type="checkbox" ${settings.isrcEnrichmentEnabled !== false ? "checked" : ""} data-action="isrc" />
            </label>
            <label class="toggle-row">
              <span>Offline-only mode</span>
              <input type="checkbox" ${settings.offlineOnlyMode ? "checked" : ""} data-action="offline" />
            </label>
            <label class="toggle-row">
              <span>Keep display awake</span>
              <input type="checkbox" ${settings.keepAwake ? "checked" : ""} data-action="keep-awake" />
            </label>
          </div>

          <div class="settings-group">
            <div class="settings-group-title">API Credentials (Windows Credential Manager)</div>
            <div class="helper-note">Stored securely per-user outside settings.json. Keys are never echoed back.</div>
            <label class="toggle-row" style="gap:8px">
              <span>Musixmatch <span style="opacity:0.65;font-size:10px">(${this.credentials.musixmatchConfigured ? "Configured" : "Not set"})</span></span>
              <span style="display:flex;gap:6px;align-items:center">
                <input type="password" autocomplete="new-password" spellcheck="false" class="inspector-select" style="width:150px" placeholder="API key (BYO)" data-cred-input="musixmatch.apiKey" />
                <button class="cinema-btn" data-cred-save="musixmatch.apiKey">Save</button>
                <button class="cinema-btn" data-cred-clear="musixmatch.apiKey">Clear</button>
              </span>
            </label>
            <label class="toggle-row" style="gap:8px">
              <span>Cider token <span style="opacity:0.65;font-size:10px">(${this.credentials.ciderConfigured ? "Configured" : "Not set"})</span></span>
              <span style="display:flex;gap:6px;align-items:center">
                <input type="password" autocomplete="new-password" spellcheck="false" class="inspector-select" style="width:150px" placeholder="Local TTML token" data-cred-input="cider.appToken" />
                <button class="cinema-btn" data-cred-save="cider.appToken">Save</button>
                <button class="cinema-btn" data-cred-clear="cider.appToken">Clear</button>
              </span>
            </label>
          </div>
        </div>

        <div class="settings-footer">
          ${this.actionError ? `<span class="helper-note" role="alert" style="max-width:45%;overflow-wrap:anywhere">${escapeHtml(this.actionError)}</span>` : ""}
          <button class="accent-btn is-secondary" data-action="reset">Reset defaults</button>
          <div style="flex:1"></div>
          <button class="accent-btn" data-action="close">Done</button>
        </div>
      </div>
    `;

    const body = this.root.querySelector<HTMLElement>(".settings-body");
    if (body) body.scrollTop = scrollTop;
    for (const credential of typedCredentials) {
      const input = this.root.querySelector<HTMLInputElement>(`[data-cred-input='${credential.account}']`);
      if (input) {
        input.value = credential.value;
        if (credential.focused) {
          input.focus({ preventScroll: true });
          if (credential.start !== null && credential.end !== null) input.setSelectionRange(credential.start, credential.end);
        }
      }
    }
    this.root.querySelector("[data-action='update-primary']")?.addEventListener("click", () => void this.primaryUpdateAction());
    this.root.querySelector("[data-action='update-discard']")?.addEventListener("click", () => void this.discardAvailableUpdate());
    this.root.querySelector<HTMLInputElement>("[data-action='update-periodic']")?.addEventListener("change", event => {
      const enabled = (event.target as HTMLInputElement).checked;
      if (!this.updateStatus || (enabled && (this.updateStatus.phase === "disabled" || this.settings.offlineOnlyMode))) {
        this.refreshUpdateCard();
        return;
      }
      if (enabled === this.updateStatus.periodicChecks) return;
      void this.runUpdateRequest(() => api.setPeriodicUpdateChecks(enabled), "Could not save the automatic-check preference.");
    });
    this.refreshUpdateCard();
    if (activeUpdateControl && ["update-primary", "update-discard", "update-periodic"].includes(activeUpdateControl)) {
      const control = this.root.querySelector<HTMLElement>("[data-action='" + activeUpdateControl + "']");
      if (control && !control.hidden && !(control as HTMLButtonElement).disabled) control.focus({ preventScroll: true });
    }
    this.root.querySelector<HTMLSelectElement>("[data-action='theme']")?.addEventListener("change", (e) => {
      void this.patch({ appTheme: (e.target as HTMLSelectElement).value });
    });
    this.root.querySelector<HTMLSelectElement>("[data-action='placement']")?.addEventListener("change", (e) => {
      void this.patch({ overlayPlacement: (e.target as HTMLSelectElement).value });
    });
    this.root.querySelector<HTMLInputElement>("[data-action='text-scale']")?.addEventListener("change", (e) => {
      void this.patch({ textScale: parseFloat((e.target as HTMLInputElement).value) || 1.0 });
    });
    const opacityInput = this.root.querySelector<HTMLInputElement>("[data-action='overlay-opacity']");
    opacityInput?.addEventListener("input", () => {
      const label = this.root.querySelector<HTMLElement>("[data-opacity-label]");
      if (label) label.textContent = `Opacity (${Math.round(Number(opacityInput.value) * 100)}%)`;
    });
    opacityInput?.addEventListener("change", () => {
      // Commit once on release instead of rebuilding the DOM and writing full
      // settings for every intermediate drag position.
      void this.patch({ overlayOpacity: parseFloat(opacityInput.value) || 1.0 });
    });
    this.root.querySelector<HTMLInputElement>("[data-action='overlay-enabled']")?.addEventListener("change", (e) => {
      void this.patch({ overlayEnabled: (e.target as HTMLInputElement).checked });
    });
    this.root.querySelector<HTMLInputElement>("[data-action='overlay-top']")?.addEventListener("change", (e) => {
      void this.patch({ overlayAlwaysOnTop: (e.target as HTMLInputElement).checked });
    });
    this.root.querySelector<HTMLInputElement>("[data-action='lrclib']")?.addEventListener("change", (e) => {
      void this.patch({ lrclibEnabled: (e.target as HTMLInputElement).checked });
    });
    this.root.querySelector<HTMLInputElement>("[data-action='ovh']")?.addEventListener("change", (e) => {
      void this.patch({ lyricsOvhEnabled: (e.target as HTMLInputElement).checked });
    });
    this.root.querySelector<HTMLInputElement>("[data-action='isrc']")?.addEventListener("change", (e) => {
      void this.patch({ isrcEnrichmentEnabled: (e.target as HTMLInputElement).checked });
    });
    this.root.querySelector<HTMLInputElement>("[data-action='offline']")?.addEventListener("change", (e) => {
      void this.patch({ offlineOnlyMode: (e.target as HTMLInputElement).checked });
    });
    this.root.querySelector<HTMLInputElement>("[data-action='keep-awake']")?.addEventListener("change", (e) => {
      void this.patch({ keepAwake: (e.target as HTMLInputElement).checked });
    });
    this.root.querySelectorAll<HTMLButtonElement>("[data-cred-save]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const acct = btn.dataset.credSave as "musixmatch.apiKey" | "cider.appToken";
        const input = this.root.querySelector<HTMLInputElement>(`[data-cred-input='${acct}']`);
        const val = input?.value ?? "";
        this.pendingCredentialWrites++;
        this.refreshUpdateCard();
        void api.setProviderCredential(acct, val).then((status) => {
          this.credentials = status;
          const current = this.root.querySelector<HTMLInputElement>(`[data-cred-input='${acct}']`);
          if (current?.value === val) current.value = "";
          this.actionError = "";
          this.render();
        }).catch(error => this.reportActionError("Save credential", error)).finally(() => {
          this.pendingCredentialWrites--;
          this.refreshUpdateCard();
        });
      });
    });
    this.root.querySelectorAll<HTMLButtonElement>("[data-cred-clear]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const acct = btn.dataset.credClear as "musixmatch.apiKey" | "cider.appToken";
        this.pendingCredentialWrites++;
        this.refreshUpdateCard();
        void api.deleteProviderCredential(acct).then((status) => {
          this.credentials = status;
          const input = this.root.querySelector<HTMLInputElement>(`[data-cred-input='${acct}']`);
          if (input) input.value = "";
          this.actionError = "";
          this.render();
        }).catch(error => this.reportActionError("Clear credential", error)).finally(() => {
          this.pendingCredentialWrites--;
          this.refreshUpdateCard();
        });
      });
    });
    this.root.querySelectorAll<HTMLInputElement>("[data-display-id]").forEach((cb) => {
      cb.addEventListener("change", () => {
        const selected = Array.from(this.root.querySelectorAll<HTMLInputElement>("[data-display-id]"))
          .filter((x) => x.checked)
          .map((x) => x.dataset.displayId!)
          .filter(Boolean);
        void this.patch({ displayIDs: selected });
      });
    });
    this.root.querySelector("[data-action='reset']")?.addEventListener("click", () => {
      void this.queueSettingsWrite("Reset preferences", () => api.resetSettings());
    });
    this.root.querySelectorAll("[data-action='close']").forEach((btn) => {
      btn.addEventListener("click", () => void api.closeSettingsWindow().catch(error => this.reportActionError("Close preferences", error)));
    });
  }
}
