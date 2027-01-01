import { api } from "../api";
import { AfterglowStageHost } from "../renderers/stageHost";
import { selectLyricPresentation, timedLineIndex } from "../renderers/lyricPresentation";
import { PreviewClock } from "../renderers/previewClock";
import { PlaybackFrameClock } from "../renderers/playbackFrameClock";
import { mergePlaybackTick } from "./playbackEvents";
import { METAL_SHADER_MODES } from "../shaders/metalShaders";
import type {
  AudioCaptureStatus,
  AudioFrame,
  BootstrapState,
  DiagnosticsReport,
  LiveLyricsState,
  LivePlaybackState,
  LyricLine,
  LyricDocument,
  PersistedState,
  RuntimeStreamPacket,
  WindowState,
} from "../types";
import { icons, styleIcon } from "./icons";
import { ViewArtworkTheme, themeIsDark } from "./artworkTheme";
import { validEmbeddedArtwork } from "../renderers/artworkPalette";
import { privateErrorText, privateDiagnosticText, privateActionError } from "./privacy";


interface LyricsEditorDraft {
  trackIdentity: string | null;
  title: string;
  artist: string;
  text: string;
  saving: boolean;
  error: string;
}

interface UIState {
  bootstrap: BootstrapState;
  settings: PersistedState;
  windows: WindowState;
  livePlayback: LivePlaybackState;
  liveLyrics: LiveLyricsState;
  audioStatus: AudioCaptureStatus;
  audioFrame: AudioFrame;
  selectedAudioDeviceId: string;
  selectedShaderMode: number | null | undefined;
  sidebarOverride: boolean;
  inspectorOverride: boolean;
  studioView: "listening" | "immersive";
  galleryCollapsed: boolean;
  themeMenuOpen: boolean;
  activeModal: null | "diagnostics" | "editor" | "folder";
  diagnostics: DiagnosticsReport | null;
  lastStreamPacket: RuntimeStreamPacket | null;
  samplePreviewPlaying: boolean;
  samplePreviewPosition: number;
  statusMessage: string;
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

/** Serialize only the existing lyric document. LRC can carry exact word
 * starts when those words are present and align with the original line text. */
function lrcTimestamp(secs: number): string {
  const ms = Math.max(0, Math.round((Number.isFinite(secs) ? secs : 0) * 1000));
  const minutes = Math.floor(ms / 60000).toString().padStart(2, "0");
  const second = Math.floor(ms / 1000) % 60;
  return `${minutes}:${second.toString().padStart(2, "0")}.${(ms % 1000).toString().padStart(3, "0")}`;
}

function exportExistingLyrics(document: LyricDocument): string {
  if (document.timing === "plain") return document.lines.map(line => line.text).join("\n");
  return document.lines.map(line => {
    let body = line.text;
    if (document.timing === "word" && line.words.length) {
      let cursor = 0;
      let tagged = "";
      let aligned = true;
      for (const word of line.words) {
        const at = line.text.indexOf(word.text, cursor);
        if (!word.text || at < 0 || !Number.isFinite(word.start)) { aligned = false; break; }
        tagged += line.text.slice(cursor, at) + "<" + lrcTimestamp(word.start) + ">" + word.text;
        cursor = at + word.text.length;
      }
      if (aligned) body = tagged + line.text.slice(cursor);
    }
    return "[" + lrcTimestamp(line.start) + "]" + body;
  }).join("\n");
}

function scrubProgress(position: number, duration: number): string {
  const ratio = Number.isFinite(position) && Number.isFinite(duration) && duration > 0 ? position / duration : 0;
  return `${(Math.max(0, Math.min(1, ratio)) * 100).toFixed(2)}%`;
}

function formatTime(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `${m}:${rem.toString().padStart(2, "0")}`;
}

export class StudioApp {
  private root: HTMLElement;
  private state: UIState;
  private previewTimer: number | null = null;
  private previewActionPending = false;
  private fullscreenActionPending = false;
  private studioFullscreenPending: boolean | null = null;
  private exitStudioFullscreenAfterPending = false;
  private studioFullscreenEscapeHeld = false;
  private studioHudFullscreen = false;
  private studioHudVisible = true;
  private studioHudKeyboard = false;
  private studioHudDeadline = 0;
  private studioHudTimer: number | null = null;
  private previewClock: PreviewClock;
  private playbackClock: PlaybackFrameClock;
  private timelineActiveIndex: number | null = null;
  private timelineRows: HTMLElement[] = [];
  private lastPlaybackSeq = 0;
  private stageHost: AfterglowStageHost;
  private artworkTheme = new ViewArtworkTheme(() => this.applyArtworkShell());
  private confirmedSettings: PersistedState;
  private settingsWriteTail: Promise<void> = Promise.resolve();
  private pendingSettingsWrites = 0;
  private interactionPointer: number | null = null;
  private releaseInteractionTimer: number | null = null;
  private deferredRender = false;
  private editorDraft: LyricsEditorDraft | null = null;
  private folderDraft: { path: string; saving: boolean; error: string } | null = null;
  private lyricImportInput: HTMLInputElement;
  private importTrackIdentity: string | null = null;
  private focusAfterRender: string | null = null;
  private drawerReturnFocus = "[data-action='toggle-sidebar']";
  private modalReturnFocus: string | null = null;
  private pendingLyricsScroll: "lyrics" | "sync" | null = null;

  constructor(root: HTMLElement, bootstrap: BootstrapState) {
    this.root = root;
    // Keep the user-selected file input outside the re-rendered Studio. A
    // native file dialog may outlive an asynchronous metadata/settings update.
    this.lyricImportInput = document.createElement("input");
    this.lyricImportInput.type = "file";
    this.lyricImportInput.accept = ".lrc,.txt,text/plain";
    this.lyricImportInput.hidden = true;
    this.lyricImportInput.dataset.lyricsImportFile = "";
    this.lyricImportInput.addEventListener("change", () => {
      const file = this.lyricImportInput.files?.[0];
      const identity = this.importTrackIdentity;
      this.lyricImportInput.value = "";
      this.importTrackIdentity = null;
      if (file && identity) void this.readSelectedLyricsFile(file, identity);
    });
    (root.parentElement ?? document.body).appendChild(this.lyricImportInput);
    this.stageHost = new AfterglowStageHost({
      enableWebGL2: true,
      adaptiveDpr: true,
      // Start with the CPU/artwork stage; a GPU driver must never block Studio
      // construction or the transport and fullscreen controls. Explicit shader
      // modes still use the existing dedicated render worker.
      workerWebGL2: true,
      shaderModeOverride: undefined,
      onDiagnostic: (stage, details) => this.reportStageDiagnostic(stage, details),
    });
    window.addEventListener("beforeunload", () => { this.clearStudioHudTimer(); this.stopTransportLoop(); this.artworkTheme.dispose(); this.stageHost.dispose(); });

    this.state = {
      bootstrap,
      settings: bootstrap.settings,
      windows: bootstrap.windows,
      livePlayback: bootstrap.livePlayback,
      liveLyrics: bootstrap.liveLyrics,
      audioStatus: bootstrap.audioStatus,
      audioFrame: bootstrap.audio,
      selectedAudioDeviceId: "",
      selectedShaderMode: undefined,
      sidebarOverride: false,
      inspectorOverride: false,
      studioView: "listening",
      galleryCollapsed: false,
      themeMenuOpen: false,
      activeModal: null,
      diagnostics: null,
      lastStreamPacket: null,
      samplePreviewPlaying: bootstrap.preview.playing,
      samplePreviewPosition: bootstrap.preview.positionSecs,
      statusMessage: bootstrap.statusMessage ? privateErrorText(bootstrap.statusMessage) : "",
    };
    this.lastPlaybackSeq = bootstrap.livePlayback.seq ?? 0;
    this.confirmedSettings = bootstrap.settings;
    this.previewClock = new PreviewClock(bootstrap.preview, bootstrap.sampleLoopDurationSecs);
    this.playbackClock = new PlaybackFrameClock(bootstrap.livePlayback);
    // Keep the DOM node receiving an input event alive until the click/change completes.
    this.root.addEventListener("pointerdown", (event) => {
      if ((event.target as Element | null)?.closest("[data-action]")) {
        if (this.releaseInteractionTimer !== null) window.clearTimeout(this.releaseInteractionTimer);
        this.interactionPointer = event.pointerId;
      }
    }, true);
    const release = (event: PointerEvent) => {
      if (this.interactionPointer !== event.pointerId) return;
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

    // Only local input wakes the fullscreen chrome. Metadata, artwork,
    // playback ticks and stage resize never reset the idle deadline.
    const wakeFromPointer = () => {
      this.studioHudKeyboard = false;
      this.wakeStudioHud();
    };
    window.addEventListener("pointermove", wakeFromPointer, { capture: true, passive: true });
    window.addEventListener("pointerdown", wakeFromPointer, { capture: true, passive: true });
    window.addEventListener("wheel", wakeFromPointer, { capture: true, passive: true });
    window.addEventListener("touchstart", wakeFromPointer, { capture: true, passive: true });
    window.addEventListener("keydown", event => {
      if (!this.studioHudFullscreen) return;
      // Only real keyboard interaction can hold focused chrome visible.
      // A pointer click/programmatic fullscreen focus must not pin the HUD.
      if (event.key === "Tab" || (event.key !== "Escape" &&
          document.activeElement instanceof HTMLElement &&
          document.activeElement.matches(":focus-visible"))) {
        this.studioHudKeyboard = true;
      }
      this.wakeStudioHud();
    }, true);
    window.addEventListener("blur", () => { this.studioHudKeyboard = false; });

    // Native Studio fullscreen retains this WebView and can outlive focus on
    // a re-rendered dock button. Escape must restore the OS window first,
    // without switching the selected in-app presentation or closing drawers.
    window.addEventListener("keydown", event => {
      if (event.key !== "Escape" ||
          (!this.state.windows.studioFullscreen && this.studioFullscreenPending !== true &&
            !(event.repeat && this.studioFullscreenEscapeHeld))) return;
      event.preventDefault();
      event.stopPropagation();
      if (event.repeat && this.studioFullscreenEscapeHeld) return;
      this.studioFullscreenEscapeHeld = true;
      if (this.studioFullscreenPending === true) {
        this.exitStudioFullscreenAfterPending = true;
      } else if (this.studioFullscreenPending !== false) {
        void this.changeStudioFullscreen(false);
      }
    }, true);
    window.addEventListener("keyup", event => {
      if (event.key === "Escape") this.studioFullscreenEscapeHeld = false;
    }, true);

    // CSS owns the responsive layout. Resize never rebuilds controls or resets drawers.
    // StageHost observes its own size; no duplicate synchronous render on resize.
    this.root.addEventListener("keydown", event => {
      if (event.defaultPrevented) return;
      if (event.key === "Tab") {
        const activeDialog = this.root.querySelector<HTMLElement>(".modal-sheet") ??
          (this.state.sidebarOverride ? this.root.querySelector<HTMLElement>("#studio-library") :
            this.state.inspectorOverride ? this.root.querySelector<HTMLElement>("#studio-controls") : null);
        if (activeDialog) {
          const focusable = Array.from(activeDialog.querySelectorAll<HTMLElement>(
            "button:not([disabled]), input:not([disabled]):not([type=hidden]), select:not([disabled]), textarea:not([disabled]), summary, a[href], [tabindex]:not([tabindex='-1'])",
          )).filter(el => el.getClientRects().length > 0 && !el.closest("[hidden], [inert]") && el.tabIndex >= 0);
          const first = focusable[0];
          const last = focusable[focusable.length - 1];
          const active = document.activeElement;
          if (first && last && (!activeDialog.contains(active) || (event.shiftKey ? active === first : active === last))) {
            event.preventDefault();
            (event.shiftKey ? last : first).focus();
          }
        }
        return;
      }
      if (event.key !== "Escape") return;
      if (this.state.activeModal) {
        if (this.editorDraft?.saving || this.folderDraft?.saving) return;
        event.preventDefault();
        void this.handleClick("close-modal", {} as DOMStringMap);
      } else if (this.state.themeMenuOpen) {
        event.preventDefault();
        this.state.themeMenuOpen = false;
        this.focusAfterRender = "[data-action='toggle-theme-menu']";
        this.render();
      } else if (this.state.sidebarOverride || this.state.inspectorOverride) {
        event.preventDefault();
        this.closeDrawers();
      } else if (this.state.studioView === "immersive") {
        event.preventDefault();
        this.setStudioView("listening");
      }
    });
    document.addEventListener("click", (e) => {
      if (this.state.themeMenuOpen && !(e.target as HTMLElement)?.closest(".theme-menu-wrap")) {
        this.state.themeMenuOpen = false;
        this.render();
      }
    });

    this.applyTheme();
    this.stageHost.setRenderProvider(() => this.buildStageFrameInput());
    this.stageHost.startLoop();
    this.render();
    this.subscribeRuntimeChannel();
    this.refreshTransportLoop();
    void api.onSettingsChanged((next) => {
      // A save event may precede its invoke response. Do not roll back a newer optimistic selection.
      if (this.pendingSettingsWrites > 0) return;
      this.confirmedSettings = next;
      this.state.settings = next;
      this.applyTheme();
      this.render();
    });
    void api.onWindowsChanged((next) => {
      this.state.windows = next;
      this.render();
    });
    void api.onPreviewChanged((next) => {
      const wasPlaying = this.state.samplePreviewPlaying;
      this.previewClock.set(next);
      this.state.samplePreviewPlaying = next.playing;
      this.state.samplePreviewPosition = next.positionSecs;
      if (!this.state.livePlayback.hasSession) {
        this.refreshTransportLoop();
        if (next.playing !== wasPlaying) this.render();
        else this.updatePreviewDomOnly();
      }
    });
    void api.subscribePlaybackEvents((next) => {
      if (next.seq <= this.lastPlaybackSeq) return;
      this.lastPlaybackSeq = next.seq;
      const prevId = this.state.livePlayback.activeIdentity;
      const prevHas = this.state.livePlayback.hasSession;
      const prevPlaying = this.state.livePlayback.isPlaying;
      const prevMon = this.state.livePlayback.monitoringEnabled;
      const prevError = this.state.livePlayback.error;
      const previousSnapshot = this.state.livePlayback.snapshot;
      this.playbackClock.set(next);
      this.state.livePlayback = next;
      if (prevHas !== next.hasSession || previousSnapshot?.artworkDataUrl !== next.snapshot?.artworkDataUrl) this.refreshArtworkTheme();
      this.refreshTransportLoop();
      if (next.error) {
        this.state.statusMessage = privateErrorText(next.error);
      } else if (next.hasSession && next.snapshot) {
        this.state.statusMessage = `${next.snapshot.playerLabel} · ${next.snapshot.playbackStatus}`;
      } else if (next.monitoringEnabled) {
        this.state.statusMessage = next.error ? "GSMTC error" : "Monitoring · waiting for track";
      } else {
        this.state.statusMessage = "GSMTC ready · connect player";
      }
      if (
        prevId !== next.activeIdentity ||
        prevHas !== next.hasSession ||
        prevPlaying !== next.isPlaying ||
        prevMon !== next.monitoringEnabled ||
        prevError !== next.error ||
        previousSnapshot?.title !== next.snapshot?.title ||
        previousSnapshot?.artist !== next.snapshot?.artist ||
        previousSnapshot?.playerLabel !== next.snapshot?.playerLabel ||
        previousSnapshot?.artworkDataUrl !== next.snapshot?.artworkDataUrl ||
        previousSnapshot?.playbackStatus !== next.snapshot?.playbackStatus ||
        previousSnapshot?.canSeek !== next.snapshot?.canSeek ||
        previousSnapshot?.canNext !== next.snapshot?.canNext ||
        previousSnapshot?.canPrevious !== next.snapshot?.canPrevious
      ) {
        this.render();
      } else if (!next.isPlaying) {
        // The 20Hz transport ticker handles ordinary playing-clock packets.
        // Paused seeks still update immediately without a timer.
        this.updateLiveTimeDomOnly();
      }
    }, (tick) => {
      const next = mergePlaybackTick(this.state.livePlayback, tick);
      if (!next) return;
      this.lastPlaybackSeq = next.seq;
      this.playbackClock.set(next);
      this.state.livePlayback = next;
      // The stage reads the clock at display refresh; transport DOM uses its
      // independent 20Hz timer. No metadata/status render for a clock tick.
    }).catch(() => console.warn("Playback subscription failed"));
    void api.onLyricsChanged((next) => {
      this.state.liveLyrics = next;
      this.render();
    });
    void api.onAudioStatus((next) => {
      const previous = this.state.audioStatus;
      this.state.audioStatus = next;
      // Meter packets can change counters without changing any visible controls.
      if (previous.capturing !== next.capturing ||
          previous.stateLabel !== next.stateLabel ||
          previous.deviceId !== next.deviceId ||
          previous.deviceName !== next.deviceName ||
          previous.error !== next.error ||
          JSON.stringify(previous.format) !== JSON.stringify(next.format) ||
          JSON.stringify(previous.availableDevices) !== JSON.stringify(next.availableDevices)) {
        this.render();
      } else {
        this.updateAudioMetersDomOnly(this.state.audioFrame);
      }
    });
    void api.subscribeAudioStream((pkt) => {
      this.state.audioFrame = pkt.frame;
      this.state.audioStatus.framesProcessed = pkt.framesProcessed;
      this.state.audioStatus.framesPublished = pkt.framesPublished;
      this.state.audioStatus.publishedHz = pkt.publishedHz;
      this.updateAudioMetersDomOnly(pkt.frame);
    });
  }

  private reportStageDiagnostic(stage: string, details: Record<string, unknown>): void {
    const reporter = (globalThis as typeof globalThis & {
      __agNativeFullscreenQaTrace?: (stage: string, details: Record<string, unknown>) => void;
    }).__agNativeFullscreenQaTrace;
    if (typeof reporter === "function") {
      try { reporter(`studio-${stage}`, details); } catch { /* diagnostic only */ }
    }
  }

  private updateAudioMetersDomOnly(frame: AudioFrame): void {
    const bars = this.root.querySelectorAll<HTMLElement>("[data-spec-bar]");
    bars.forEach((bar, i) => {
      const val = frame.spectrum[i] ?? 0;
      const pct = Math.max(6, Math.min(100, Math.round(val * 100)));
      const height = `${pct}%`;
      if (bar.style.height !== height) bar.style.height = height;
    });
    const map: Array<[string, number]> = [
      ["bass", frame.bass],
      ["mid", frame.mid],
      ["high", frame.high],
      ["beat", frame.beatIntensity],
    ];
    for (const [k, v] of map) {
      const el = this.root.querySelector<HTMLElement>(`[data-meter='${k}']`);
      const width = `${Math.max(0, Math.min(100, Math.round(v * 100)))}%`;
      if (el && el.style.width !== width) el.style.width = width;
    }
    const label = this.root.querySelector<HTMLElement>("[data-bind='audio-signal-label']");
    if (label) {
      const text = !this.state.audioStatus.capturing ? "Stopped"
        : this.state.audioStatus.error ? this.state.audioStatus.stateLabel
        : frame.isSilent ? `Silent · ${this.state.audioStatus.publishedHz.toFixed(1)} Hz`
        : `Live · RMS ${(frame.rms * 100).toFixed(0)}% · ${this.state.audioStatus.publishedHz.toFixed(1)} Hz`;
      if (label.textContent !== text) label.textContent = text;
    }
  }

  private async subscribeRuntimeChannel(): Promise<void> {
    try {
      await api.subscribeRuntimeStream((packet) => {
        this.state.lastStreamPacket = packet;
      });
    } catch (err) {
      this.state.statusMessage = `IPC stream error: ${privateErrorText(err)}`;
      this.render();
    }
  }

  private applyTheme(): void {
    const theme = this.state.settings.appTheme ?? "Midnight";
    document.documentElement.setAttribute("data-theme", theme);
    this.refreshArtworkTheme();
  }

  private refreshArtworkTheme(): void {
    this.artworkTheme.update(this.state.settings, this.state.livePlayback, themeIsDark(this.state.settings, this.state.bootstrap.catalog.themes));
    this.applyArtworkShell();
  }

  private applyArtworkShell(): void {
    this.artworkTheme.applyShell(this.root.querySelector<HTMLElement>(".studio-root"));
  }

  private async persistPatch(patch: Partial<PersistedState>): Promise<boolean> {
    const next: PersistedState = { ...this.state.settings, ...patch };
    this.state.settings = next;
    this.pendingSettingsWrites++;
    this.applyTheme();
    // The provider and loop are established at boot. Schedule persistence
    // before attempting visual work so an exception cannot wedge the queue.
    let saved = false;
    const task = this.settingsWriteTail.catch(() => {}).then(async () => {
      try {
        this.confirmedSettings = await api.saveSettings({ ...this.confirmedSettings, ...patch });
        saved = true;
      } catch (err) {
        this.state.statusMessage = `Failed to save settings: ${privateErrorText(err)}`;
      } finally {
        this.pendingSettingsWrites--;
        if (this.pendingSettingsWrites === 0) {
          this.state.settings = this.confirmedSettings;
          this.applyTheme();
          this.render();
        }
      }
    });
    this.settingsWriteTail = task;
    this.render();
    await task;
    return saved;
  }

  // Stage rendering reads the monotonic clock independently at display refresh.
  // Transport controls only need a 20Hz scrubber; avoid duplicate frame loops
  // and repeated DOM mutation for unchanged clock labels and timeline rows.
  private refreshTransportLoop(): void {
    const playing = this.state.livePlayback.hasSession
      ? this.state.livePlayback.isPlaying : this.state.samplePreviewPlaying;
    if (!playing) { this.stopTransportLoop(); return; }
    if (this.previewTimer !== null) return;
    this.previewTimer = window.setInterval(() => {
      if (this.state.livePlayback.hasSession) this.updateLiveTimeDomOnly();
      else {
        this.state.samplePreviewPosition = this.previewClock.position();
        this.updatePreviewDomOnly();
      }
    }, 50);
  }

  private stopTransportLoop(): void {
    if (this.previewTimer !== null) {
      window.clearInterval(this.previewTimer);
      this.previewTimer = null;
    }
  }

  private async toggleSamplePreview(): Promise<void> {
    if (this.previewActionPending) return;
    this.previewActionPending = true;
    const previous = { playing: this.state.samplePreviewPlaying, positionSecs: this.previewClock.position() };
    const next = { playing: !previous.playing, positionSecs: previous.positionSecs };
    const apply = (value: typeof next) => {
      this.previewClock.set(value);
      this.state.samplePreviewPlaying = value.playing;
      this.state.samplePreviewPosition = value.positionSecs;
      this.refreshTransportLoop();
      this.render();
    };
    apply(next);
    try {
      const saved = await api.updatePreviewState(next);
      // The host response is authoritative; restore the prior state if rejected.
      apply(saved);
    } catch (err) {
      apply(previous);
      this.reportActionError("Sample preview", err);
    } finally {
      this.previewActionPending = false;
    }
  }

  private lyricPresentation() {
    return selectLyricPresentation(this.state.livePlayback, this.state.liveLyrics, this.state.bootstrap.sampleLyrics);
  }

  private activeLines(): LyricLine[] {
    return this.lyricPresentation().document.lines;
  }

  private buildStageFrameInput() {
    const hasLive = this.state.livePlayback.hasSession && this.state.livePlayback.snapshot !== null;
    const snap = this.state.livePlayback.snapshot;
    const presentation = this.lyricPresentation();
    const doc = presentation.document;
    return {
      presentationMode: presentation.mode,
      presentationMessage: presentation.message,
      settings: this.artworkTheme.stageSettings(this.state.settings),
      document: doc,
      positionSecs: hasLive ? this.playbackClock.position() : this.previewClock.position(),
      durationSecs: hasLive
        ? Math.max(1, this.state.livePlayback.durationSecs)
        : this.state.bootstrap.sampleLoopDurationSecs,
      isPlaying: hasLive ? this.state.livePlayback.isPlaying : this.state.samplePreviewPlaying,
      isSample: !hasLive,
      sourceLabel: hasLive ? (snap?.playerLabel ?? "LIVE") : "SAMPLE",
      trackTitle: hasLive ? (snap?.title ?? doc.title) : doc.title,
      trackArtist: hasLive ? (snap?.artist ?? doc.artist) : doc.artist,
      trackKey: hasLive ? (snap?.sessionIdentity ?? doc.title) : doc.title,
      trackGenre: hasLive ? snap?.genres.join(" ") : undefined,
      artworkDataUrl: hasLive ? (snap?.artworkDataUrl ?? null) : null,
      audio: this.state.audioFrame,
    };
  }

  private updateLiveTimeDomOnly(): void {
    this.updateTransportDomOnly(this.playbackClock.position(), Math.max(1, this.state.livePlayback.durationSecs));
  }

  private updatePreviewDomOnly(): void {
    this.updateTransportDomOnly(this.state.samplePreviewPosition);
  }

  private updateTransportDomOnly(pos: number, duration?: number): void {
    const timeEl = this.root.querySelector<HTMLElement>("[data-bind='time-current']");
    const label = formatTime(pos);
    if (timeEl && timeEl.textContent !== label) timeEl.textContent = label;
    const scrubber = this.root.querySelector<HTMLInputElement>("[data-bind='scrubber']");
    if (scrubber && this.interactionPointer === null) {
      if (duration !== undefined && scrubber.max !== String(duration)) scrubber.max = String(duration);
      const value = duration === undefined ? pos : Math.min(pos, duration);
      // A range with step=.05 rounds to 50ms anyway.
      const rounded = Math.round(value * 20) / 20;
      if (Math.abs(Number(scrubber.value) - rounded) > .001) scrubber.value = String(rounded);
      const progress = scrubProgress(Number(scrubber.value), Number(scrubber.max));
      if (scrubber.style.getPropertyValue("--scrub-progress") !== progress) {
        scrubber.style.setProperty("--scrub-progress", progress);
      }
    }
    if (!this.timelineRows.length) return;
    const activeIdx = this.findActiveLineIndex(pos);
    if (activeIdx === this.timelineActiveIndex) return;
    if (this.timelineActiveIndex !== null) this.timelineRows[this.timelineActiveIndex]?.classList.remove("is-active");
    if (activeIdx !== null) this.timelineRows[activeIdx]?.classList.add("is-active");
    this.timelineActiveIndex = activeIdx;
  }

  private findActiveLineIndex(pos: number, lines?: LyricLine[]): number | null {
    if (this.lyricPresentation().mode === "plain") return null;
    return timedLineIndex(lines ?? this.activeLines(), pos);
  }

  private headerCopy(): { title: string; subtitle: string } {
    const { settings, bootstrap } = this.state;
    const exp = settings.activeExperience ?? "Engines";
    if (exp === "Kinetic Pro") {
      return {
        title: settings.kineticTypography?.activePreset ?? "Blur Emergence",
        subtitle: "Kinetic Pro · kinetic typography",
      };
    }
    if (exp === "Notification Flow") {
      return {
        title: "Notification Flow",
        subtitle: `Liquid Glass stacked lyric cards · ${settings.notificationFlow?.backgroundStyle ?? "Ambient Violet"}`,
      };
    }
    if (settings.flowLyricsEnabled || settings.selectedEngine === "Flow") {
      return {
        title: "Flow Lyrics",
        subtitle: "A live seven-line window follows the playback clock.",
      };
    }
    const engine = settings.selectedEngine ?? "Kinetic";
    if (engine === "Motion 30") {
      const sys = bootstrap.catalog.motionSystems.find(
        (m) => m.id === (settings.selectedMotionSystem ?? "3D Perspective Typography"),
      );
      return {
        title: sys?.id ?? "3D Perspective Typography",
        subtitle: `${sys?.category ?? "Motion"} · ${settings.compositionMode ?? "Immersive"} · ${settings.artDirectionProfile ?? "Auto"}`,
      };
    }
    if (engine === "Presets") {
      const p = bootstrap.catalog.presets.find(
        (x) => x.id === (settings.selectedPreset ?? "Word Slam"),
      );
      return {
        title: p?.id ?? "Word Slam",
        subtitle: `${p?.category ?? "Kinetic"} motion preset`,
      };
    }
    const s = bootstrap.catalog.styles.find((x) => x.id === settings.selectedStyle);
    return {
      title: s?.id ?? settings.selectedStyle,
      subtitle: s?.note ?? "Afterglow style preview",
    };
  }

  private renderSidebar(isHidden: boolean): string {
    const { catalog } = this.state.bootstrap;
    const { settings } = this.state;
    const groupsHtml = catalog.styleGroups
      .map((group) => {
        const items = catalog.styles
          .filter((s) => s.group === group)
          .map((style) => {
            const active =
              (settings.activeExperience ?? "Engines") === "Engines" &&
              !settings.flowLyricsEnabled &&
              (settings.selectedEngine ?? "Kinetic") === "Kinetic" &&
              settings.selectedStyle === style.id;
            const pinned = settings.pinnedStyles.includes(style.id);
            return `
              <button class="style-item ${active ? "is-active" : ""}" data-action="select-style" data-style="${escapeHtml(style.id)}">
                <span class="style-item-icon">${styleIcon(style.id, 11)}</span>
                <span class="style-item-name">${escapeHtml(style.id)}</span>
                ${pinned ? `<span class="style-item-pin">${icons.pin(9)}</span>` : ""}
              </button>
            `;
          })
          .join("");
        return `
          <div class="style-group">
            <div class="style-group-title">${escapeHtml(group)}</div>
            ${items}
          </div>
        `;
      })
      .join("");

    return `
      <aside id="studio-library" class="sidebar is-drawer" role="dialog" aria-modal="true" aria-label="Style library" ${isHidden ? "hidden" : ""} ${this.state.activeModal ? "inert" : ""}>
        <div class="drawer-heading">
          <div><h2>Visuals</h2><p>Set the mood of every line.</p></div>
          <button class="icon-circle" data-action="close-sidebar" title="Close style library" aria-label="Close style library">${icons.close(15)}</button>
        </div>
        ${this.renderEngineStrip()}
        <div class="sidebar-scroll">
          ${this.renderGalleryStrip()}
          <details class="style-list-details">
            <summary>All lyric styles by category <span>${catalog.styles.length}</span></summary>
            ${groupsHtml}
          </details>
        </div>
        <div class="sidebar-footer">
          <button class="pref-btn" data-action="open-settings">
            ${icons.sliders(12)} <span>Preferences</span>
          </button>
        </div>
      </aside>
    `;
  }

  private renderEngineStrip(): string {
    const { catalog } = this.state.bootstrap;
    const { settings } = this.state;
    const exp = settings.activeExperience ?? "Engines";
    const engine = settings.selectedEngine ?? "Kinetic";

    const kpActive = exp === "Kinetic Pro";
    const nfActive = exp === "Notification Flow";

    const enginePills = catalog.engines
      .map((name) => {
        const active =
          exp === "Engines" &&
          ((engine === name && !settings.flowLyricsEnabled) ||
            (name === "Flow" && Boolean(settings.flowLyricsEnabled)));
        return `<button class="engine-pill ${active ? "is-active" : ""}" data-action="select-engine" data-engine="${escapeHtml(name)}">${icons.sparkles(10)}<span>${escapeHtml(name)}</span></button>`;
      })
      .join("");

    return `
      <nav class="engine-strip" aria-label="Animation engines">
        <button class="engine-pill ${kpActive ? "is-active" : ""}" data-action="select-experience" data-exp="Kinetic Pro">${icons.type(10)}<span>Kinetic Pro</span></button>
        <button class="engine-pill ${nfActive ? "is-active" : ""}" data-action="select-experience" data-exp="Notification Flow">${icons.layers(10)}<span>Notification Flow</span></button>
        ${enginePills}
      </nav>
    `;
  }

  private renderInspector(isHidden: boolean, themeMenuHtml: string): string {
    const { catalog, sampleLyrics, capabilities } = this.state.bootstrap;
    const { settings, samplePreviewPosition, livePlayback, liveLyrics } = this.state;
    const hasLive = livePlayback.hasSession && livePlayback.snapshot !== null;
    const snap = livePlayback.snapshot;
    const currentPos = hasLive ? this.playbackClock.position() : samplePreviewPosition;
    const activeLines = this.activeLines();
    const activeLineIdx = this.findActiveLineIndex(currentPos, activeLines);
    const playerOptions = catalog.players
      .map(
        (p) =>
          `<option value="${escapeHtml(p)}" ${settings.selectedPlayer === p ? "selected" : ""}>${escapeHtml(p)}</option>`,
      )
      .join("");
    const isPinned = settings.pinnedStyles.includes(settings.selectedStyle);

    const presentation = this.lyricPresentation();
    const timelineHtml = presentation.mode === "plain"
      ? `<div class="helper-note">Unsynchronized lyrics · No timestamps</div>${activeLines.map(l => `<div class="timeline-plain-line">${escapeHtml(l.text)}</div>`).join("")}`
      : activeLines.length
      ? activeLines
          .map(
            (l, idx) => `
              <button class="timeline-line ${idx === activeLineIdx ? "is-active" : ""}" data-action="seek-line" data-start="${l.start}">
                <span class="timeline-ts">${formatTime(l.start)}</span>
                <span>${escapeHtml(l.text)}</span>
              </button>
            `,
          )
          .join("")
      : `<div class="helper-note" style="padding:8px">${
          hasLive ? escapeHtml(presentation.message) : "No lyrics."
        }</div>`;

    const livePlayerCard =
      hasLive && snap
        ? `
          <div class="live-track-card">
            ${validEmbeddedArtwork(snap.artworkDataUrl) ? `<img class="live-art" src="${escapeHtml(snap.artworkDataUrl)}" alt="" />` : ""}
            <div style="min-width:0;flex:1">
              <div class="live-title">${escapeHtml(snap.title)}</div>
              <div class="live-artist">${escapeHtml(snap.artist)}</div>
              <div class="live-meta">${escapeHtml([snap.album, snap.playerLabel, formatTime(snap.durationSecs)].filter(Boolean).join(" · "))}</div>
            </div>
          </div>
          <div class="btn-row">
            <button class="accent-btn is-secondary" data-action="player-refresh" title="Refresh player">Refresh player</button>
          </div>
        `
        : `<div class="helper-note">${
            livePlayback.monitoringEnabled
              ? livePlayback.error
                ? escapeHtml(privateErrorText(livePlayback.error))
                : "Listening for Spotify Desktop or Apple Music Windows playback…"
              : "Connect to read the active Windows media session via GSMTC."
          }</div>`;

    return `
      <aside id="studio-controls" class="inspector is-drawer" role="dialog" aria-modal="true" aria-label="Controls" ${isHidden ? "hidden" : ""} ${this.state.activeModal ? "inert" : ""}>
        <div class="drawer-heading">
          <div><h2>Tune</h2><p>Make your listening room yours.</p></div>
          <button class="icon-circle" data-action="close-inspector" title="Close controls" aria-label="Close controls">${icons.close(15)}</button>
        </div>
        <div class="inspector-scroll">
          <div class="inspector-section">
            <div class="inspector-label">Appearance & visualizer</div>
            <div class="btn-row">
              <div class="theme-menu-wrap">
                <button class="accent-btn is-secondary" data-action="toggle-theme-menu" aria-expanded="${this.state.themeMenuOpen}" title="Choose application theme">${icons.palette(12)} Theme: ${escapeHtml(settings.appTheme ?? "Midnight")}</button>
                ${themeMenuHtml}
              </div>
              <button class="accent-btn is-secondary" data-action="open-settings">${icons.sliders(12)} Preferences</button>
            </div>
            <label class="toggle-row"><span>Match lyric colors to artwork</span><input type="checkbox" ${settings.matchArtwork ? "checked" : ""} data-action="toggle-match-artwork" /></label>
            <div class="helper-note">Choose Match Artwork as the app theme for adaptive room colors. Custom lyric colors stay unchanged.</div>
            <button class="accent-btn is-secondary ${(settings.activeExperience ?? "Engines") === "Engines" && (settings.flowLyricsEnabled || settings.selectedEngine === "Flow") ? "is-accent" : ""}" data-action="toggle-flow" aria-pressed="${(settings.activeExperience ?? "Engines") === "Engines" && Boolean(settings.flowLyricsEnabled || settings.selectedEngine === "Flow")}">${icons.flow(13)} Flow Lyrics</button>
            <label class="toggle-row"><span>WebGL2 shader</span>
              <select class="shader-select inspector-select" data-action="select-shader" aria-label="Select WebGL2 Shader Mode">
                <option value="-2" ${this.state.selectedShaderMode === undefined ? "selected" : ""}>Auto</option>
                <option value="-1" ${this.state.selectedShaderMode === null ? "selected" : ""}>Off</option>
                ${METAL_SHADER_MODES.map(m => `<option value="${m.id}" ${this.state.selectedShaderMode === m.id ? "selected" : ""}>${m.id}: ${escapeHtml(m.name)}</option>`).join("")}
              </select>
            </label>
          </div>
          <div class="inspector-divider"></div>
          <div class="inspector-section">
            <div class="inspector-label">Player</div>
            <select class="inspector-select" data-action="select-player" aria-label="Media player">${playerOptions}</select>
            <button class="accent-btn ${livePlayback.monitoringEnabled ? "is-secondary" : ""}" data-action="toggle-monitoring">
              ${icons.link(11)}
              <span>${livePlayback.monitoringEnabled ? "Disconnect player" : "Connect to player"}</span>
            </button>
            <div class="chip-row">
              <span class="cap-chip"><span class="cap-dot ${capabilities.gsmtcMonitoring ? "is-ok" : ""}"></span>GSMTC</span>
              <span class="cap-chip"><span class="cap-dot ${capabilities.wasapiCapture ? "is-ok" : ""}"></span>WASAPI</span>
              <span class="cap-chip"><span class="cap-dot ${capabilities.overlayWindowStyles ? "is-ok" : ""}"></span>Overlay Win32</span>
            </div>
            ${livePlayerCard}
          </div>

          <div class="inspector-divider"></div>

          <div class="inspector-section">
            <div class="offset-header">
              <span class="inspector-label">Audio (WASAPI)</span>
              <span class="helper-note" data-bind="audio-signal-label">${
                this.state.audioStatus.capturing
                  ? this.state.audioFrame.isSilent
                    ? "Silent"
                    : `Live · RMS ${(this.state.audioFrame.rms * 100).toFixed(0)}%`
                  : "Stopped"
              }</span>
            </div>
            <select class="inspector-select" data-action="select-audio-device" aria-label="Audio output device">
              <option value="" ${this.state.selectedAudioDeviceId === "" ? "selected" : ""}>Default Output (Loopback)</option>
              ${this.state.audioStatus.availableDevices
                .map(
                  (d) =>
                    `<option value="${escapeHtml(d.id)}" ${this.state.selectedAudioDeviceId === d.id ? "selected" : ""}>${escapeHtml(d.name)}${d.isDefault ? " (Default)" : ""}</option>`,
                )
                .join("")}
            </select>
            <button class="accent-btn ${this.state.audioStatus.capturing ? "is-secondary" : ""}" data-action="toggle-audio">
              ${this.state.audioStatus.capturing ? "Stop audio capture" : "Start audio capture"}
            </button>
            <div class="spectrum-bars">
              ${this.state.audioFrame.spectrum
                .map(
                  (v) =>
                    `<span class="spectrum-bar" data-spec-bar style="height:${Math.max(6, Math.min(100, Math.round(v * 100)))}%"></span>`,
                )
                .join("")}
            </div>
            <div class="meter-grid">
              <div class="meter-cell"><span>BASS</span><div class="meter-track"><div class="meter-fill" data-meter="bass" style="width:${Math.round(this.state.audioFrame.bass * 100)}%"></div></div></div>
              <div class="meter-cell"><span>MID</span><div class="meter-track"><div class="meter-fill" data-meter="mid" style="width:${Math.round(this.state.audioFrame.mid * 100)}%"></div></div></div>
              <div class="meter-cell"><span>HIGH</span><div class="meter-track"><div class="meter-fill" data-meter="high" style="width:${Math.round(this.state.audioFrame.high * 100)}%"></div></div></div>
              <div class="meter-cell"><span>BEAT</span><div class="meter-track"><div class="meter-fill" data-meter="beat" style="width:${Math.round(this.state.audioFrame.beatIntensity * 100)}%"></div></div></div>
            </div>
            <div class="helper-note">${
              this.state.audioStatus.error
                ? escapeHtml(privateErrorText(this.state.audioStatus.error))
                : this.state.audioStatus.format
                  ? `${this.state.audioStatus.format.sampleRateHz} Hz · ${this.state.audioStatus.format.channels}ch · ${this.state.audioStatus.format.sampleFormat.toUpperCase()} · ${escapeHtml(this.state.audioStatus.deviceName ?? "")}`
                  : "Audio capture brings reactive motion to supported visuals."
            }</div>
          </div>

          <div class="inspector-divider"></div>

          ${this.renderVisualControlsSection()}

          <div class="inspector-divider"></div>

          ${this.renderBackgroundControls()}

          <div class="inspector-divider"></div>

          <div class="inspector-section" id="studio-lyrics-controls">
            <div class="inspector-label">Lyrics</div>
            <div class="btn-row">
              <button class="accent-btn" data-action="open-folder" title="Configure local lyrics directory">${icons.folder(10)} Folder</button>
              <button class="accent-btn is-secondary" data-action="import-lyrics" ${hasLive ? "" : "disabled"} title="${hasLive ? "Import an LRC or text file for the active track" : "Connect a live track to import lyrics"}">${icons.import(10)} Import</button>
              <button class="accent-btn is-secondary" data-action="open-editor">${icons.edit(10)} Edit</button>
            </div>
            <div class="helper-note">${
              hasLive
                ? `Live lookup: <strong>${escapeHtml(liveLyrics.status)}</strong>${liveLyrics.diagnostics?.winningProvider ? ` · ${escapeHtml(liveLyrics.diagnostics.winningProvider)}` : ""}`
                : `Built-in sample preview (${escapeHtml(sampleLyrics.title)}) loaded from <code>afterglow-core</code>.`
            }</div>
            <div class="timeline-box" data-bind="timeline">${timelineHtml}</div>
            <div class="btn-row">
              <button class="accent-btn is-secondary" data-action="open-diagnostics">
                ${icons.diagnostics(11)} Diagnostics
              </button>
              ${hasLive ? `<button class="accent-btn is-secondary" data-action="retry-lyrics">Retry</button>` : ""}
            </div>
          </div>

          <div class="inspector-divider"></div>

          <div class="inspector-section" id="studio-sync-controls">
            <div class="offset-header">
              <span class="inspector-label">Sync Offset</span>
              <span class="offset-val">${(hasLive ? livePlayback.offsetSecs : 0) >= 0 ? "+" : ""}${(hasLive ? livePlayback.offsetSecs : 0).toFixed(1)} s</span>
            </div>
            <input type="range" class="scrubber" min="-5" max="5" step="0.1" value="${hasLive ? livePlayback.offsetSecs : 0}" ${hasLive ? "" : "disabled"} data-action="track-offset" aria-label="Track sync offset" />
            <div class="helper-note">Saved independently for each track via <code>PersistedState</code>.</div>
          </div>

          <div class="inspector-divider"></div>

          <div class="inspector-section">
            <div class="inspector-label">Display</div>
            <label class="toggle-row">
              <span>Unlocked overlay</span>
              <input type="checkbox" ${settings.overlayEnabled ? "checked" : ""} data-action="toggle-overlay" />
            </label>
            <label class="toggle-row">
              <span>Placement</span>
              <select class="inspector-select" style="width:118px;padding:4px 7px;font-size:10px" data-action="select-placement">
                ${catalog.overlayPlacements
                  .map(
                    (p) =>
                      `<option value="${escapeHtml(p)}" ${(settings.overlayPlacement ?? "Bottom") === p ? "selected" : ""}>${escapeHtml(p)}</option>`,
                  )
                  .join("")}
              </select>
            </label>
            <label class="toggle-row">
              <span>Keep display awake</span>
              <input type="checkbox" ${settings.keepAwake ? "checked" : ""} data-action="toggle-awake" />
            </label>
            <div class="helper-note">Overlay: ${this.state.windows.overlayCount} active click-through panel(s). Display selection lives in Preferences.</div>
          </div>

          <button class="pin-btn" data-action="toggle-pin">
            ${icons.pin(11)}
            <span>${isPinned ? "Pinned to menu bar" : "Pin this style"}</span>
          </button>
        </div>
      </aside>
    `;
  }

  private renderGalleryStrip(): string {
    const { catalog } = this.state.bootstrap;
    const { settings, galleryCollapsed } = this.state;
    const exp = settings.activeExperience ?? "Engines";
    const engine = settings.selectedEngine ?? "Kinetic";

    let label = "STYLE GALLERY";
    let hint = "Select a scene · switch to Presets above for 22 animations";
    let cardsHtml = "";

    if (exp === "Kinetic Pro") {
      label = `${catalog.kineticPresets.length} KINETIC PRO PRESETS`;
      hint = "Word-safe Kinetic Pro typography · live audio & chorus aware";
      cardsHtml = catalog.kineticPresets
        .map((id) => {
          const selected = (settings.kineticTypography?.activePreset ?? "") === id;
          return `
            <button class="gallery-card ${selected ? "is-selected" : ""}" data-action="select-kinetic-preset" data-id="${escapeHtml(id)}">
              <div class="gallery-thumb">${icons.type(14)}</div>
              <div class="gallery-card-name">${escapeHtml(id)}</div>
            </button>
          `;
        })
        .join("");
    } else if (exp === "Notification Flow") {
      label = "NOTIFICATION FLOW";
      hint = "Liquid Glass stacked lyric cards · click × to dismiss";
      cardsHtml = catalog.notificationBackgrounds
        .map((bg) => {
          const selected = (settings.notificationFlow?.backgroundStyle ?? "") === bg;
          return `
            <button class="gallery-card ${selected ? "is-selected" : ""}" style="width:140px" data-action="select-nf-bg" data-id="${escapeHtml(bg)}">
              <div class="gallery-thumb" style="width:130px">${icons.layers(14)}</div>
              <div class="gallery-card-name">${escapeHtml(bg)}</div>
            </button>
          `;
        })
        .join("");
    } else if (engine === "Motion 30") {
      label = `${catalog.motionSystems.length} MOTION SYSTEMS`;
      hint = "All 30 motion graphics systems + 10 WebGL2 GPU shaders";
      cardsHtml = catalog.motionSystems
        .map((sys) => {
          const selected = (settings.selectedMotionSystem ?? "") === sys.id;
          return `
            <button class="gallery-card ${selected ? "is-selected" : ""}" data-action="select-motion-system" data-id="${escapeHtml(sys.id)}">
              <div class="gallery-thumb">
                ${icons.sparkles(14)}
                ${sys.usesGpuShader ? `<span class="gallery-badge">GPU</span>` : ""}
              </div>
              <div class="gallery-card-name">${escapeHtml(sys.id)}</div>
            </button>
          `;
        })
        .join("");
    } else if (engine === "Presets") {
      label = `${catalog.presets.length} PRESETS`;
      hint = "22 kinetic, cinematic, experimental & musical presets";
      cardsHtml = catalog.presets
        .map((preset) => {
          const selected = (settings.selectedPreset ?? "") === preset.id;
          return `
            <button class="gallery-card ${selected ? "is-selected" : ""}" data-action="select-preset" data-id="${escapeHtml(preset.id)}">
              <div class="gallery-thumb">
                <span class="gallery-badge gallery-badge-left">${escapeHtml(preset.category.slice(0, 3).toUpperCase())}</span>
                ${icons.sparkles(14)}
              </div>
              <div class="gallery-card-name">${escapeHtml(preset.id)}</div>
            </button>
          `;
        })
        .join("");
    } else {
      cardsHtml = catalog.styles
        .map((style) => {
          const selected = settings.selectedStyle === style.id;
          return `
            <button class="gallery-card ${selected ? "is-selected" : ""}" data-action="select-style" data-style="${escapeHtml(style.id)}">
              <div class="gallery-thumb">${styleIcon(style.id, 15)}</div>
              <div class="gallery-card-name">${escapeHtml(style.id)}</div>
            </button>
          `;
        })
        .join("");
    }

    return `
      <section class="gallery-strip">
        <div class="gallery-header">
          <span class="gallery-title">${escapeHtml(label)}</span>
          <span class="gallery-hint">${escapeHtml(hint)}</span>
          <button class="collapse-btn" data-action="toggle-gallery" title="${galleryCollapsed ? "Expand gallery" : "Collapse gallery"}">
            ${galleryCollapsed ? icons.chevronUp(11) : icons.chevronDown(11)}
          </button>
        </div>
        ${galleryCollapsed ? "" : `<div class="gallery-cards">${cardsHtml}</div>`}
      </section>
    `;
  }

  private renderBackgroundControls(): string {
    const { catalog } = this.state.bootstrap;
    const settings = this.state.settings;
    const select = (label:string,action:string,values:string[],current:string) =>
      `<label class="toggle-row"><span>${label}</span><select class="inspector-select" data-action="${action}">${values.map(v=>`<option value="${escapeHtml(v)}" ${current===v?"selected":""}>${escapeHtml(v)}</option>`).join("")}</select></label>`;
    const slider = (label:string,action:string,value:number,max:number,min=0,step=0.05) =>
      `<label class="inspector-slider-row"><span>${label}</span><input type="range" min="${min}" max="${max}" step="${step}" value="${value}" data-action="${action}" /><span>${value.toFixed(2)}</span></label>`;
    return `<div class="inspector-section">
      <div class="inspector-label">Artwork background</div>
      ${select("Source","bg-source",catalog.backgroundSources,settings.backgroundSourceMode??"Original Image")}
      ${select("Motion","bg-motion",catalog.backgroundMotions,settings.backgroundMotionMode??"Subtle Movement")}
      ${select("Position","bg-position",catalog.backgroundPositions,settings.backgroundPosition??"Center")}
      ${slider("Blur","bg-blur",settings.backgroundBlur??0,40,0,1)}
      ${slider("Darkness","bg-darkness",settings.backgroundDarkness??0.38,0.9)}
      ${slider("Opacity","bg-opacity",settings.backgroundOpacity??1,1,0.05)}
      <div class="helper-note">Uses artwork supplied by the active Windows media player.</div>
    </div>`;
  }

  private renderVisualControlsSection(): string {
    const { catalog } = this.state.bootstrap;
    const { settings } = this.state;
    const exp = settings.activeExperience ?? "Engines";
    const engine = settings.selectedEngine ?? "Kinetic";

    const slider = (label: string, action: string, val: number, min: number, max: number, step: number, fmt = (v: number) => v.toFixed(2)) =>
      `<label class="inspector-slider-row"><span>${escapeHtml(label)}</span><input type="range" min="${min}" max="${max}" step="${step}" value="${val}" data-action="${action}" /><span>${fmt(val)}</span></label>`;

    if (exp === "Kinetic Pro") {
      const kt = settings.kineticTypography ?? {
        activePreset: "Blur Emergence",
        fontFamily: "SF Pro Rounded",
        fontSizeScale: 1,
        fontWeight: "Bold",
        letterSpacing: 0,
        wordSpacing: 0.28,
        animationSpeed: 1,
        blurIntensity: 1,
        glowIntensity: 0.75,
        animationDuration: 0.48,
        backgroundOpacity: 1,
        wordHighlightEnabled: true,
        audioReactivity: 0.85,
      };
      return `<div class="inspector-section">
        <div class="inspector-label">Kinetic Pro</div>
        <label class="toggle-row"><span>Weight</span><select class="inspector-select" style="width:118px;padding:4px 7px;font-size:10px" data-action="kt-weight">${catalog.kineticWeights.map((w) => `<option value="${escapeHtml(w)}" ${kt.fontWeight === w ? "selected" : ""}>${escapeHtml(w)}</option>`).join("")}</select></label>
        ${slider("Size", "kt-size", kt.fontSizeScale, 0.65, 1.6, 0.05)}
        ${slider("Letter gap", "kt-letter", kt.letterSpacing, -2, 12, 0.5, (v) => v.toFixed(1))}
        ${slider("Word gap", "kt-word", kt.wordSpacing, 0.14, 0.75, 0.02)}
        ${slider("Speed", "kt-speed", kt.animationSpeed, 0.35, 2.2, 0.05)}
        ${slider("Duration", "kt-duration", kt.animationDuration, 0.16, 1.4, 0.04)}
        ${slider("Blur", "kt-blur", kt.blurIntensity, 0, 2.5, 0.1)}
        ${slider("Glow", "kt-glow", kt.glowIntensity, 0, 2, 0.05)}
        ${slider("Audio react", "kt-audio", kt.audioReactivity, 0, 2, 0.05)}
        <label class="toggle-row"><span>Highlight active word</span><input type="checkbox" ${kt.wordHighlightEnabled ? "checked" : ""} data-action="kt-highlight" /></label>
      </div>`;
    }

    if (exp === "Notification Flow") {
      const nf = settings.notificationFlow ?? {
        cardWidthScale: 0.72,
        cardHeightScale: 1,
        cornerRadius: 28,
        cardSpacing: 22,
        visibleCards: 3,
        glassTransparency: 0.2,
        backgroundBlur: 18,
        borderIntensity: 0.52,
        glowIntensity: 0.65,
        animationSpeed: 1,
        typographyScale: 1,
        fontFamily: "SF Pro Rounded",
        backgroundStyle: "Ambient Violet",
        audioReactivity: 0.75,
      };
      return `<div class="inspector-section">
        <div class="inspector-label">Notification Flow</div>
        <label class="toggle-row"><span>Cards</span><select class="inspector-select" style="width:118px;padding:4px 7px;font-size:10px" data-action="nf-cards"><option value="3" ${nf.visibleCards < 5 ? "selected" : ""}>3 stacked</option><option value="5" ${nf.visibleCards >= 5 ? "selected" : ""}>5 stacked</option></select></label>
        ${slider("Width", "nf-width", nf.cardWidthScale, 0.45, 0.94, 0.02)}
        ${slider("Height", "nf-height", nf.cardHeightScale, 0.7, 1.45, 0.05)}
        ${slider("Corner", "nf-radius", nf.cornerRadius, 12, 44, 1, (v) => `${Math.round(v)}px`)}
        ${slider("Glass tint", "nf-tint", nf.glassTransparency, 0.06, 0.55, 0.02)}
        ${slider("Border", "nf-border", nf.borderIntensity, 0.08, 1, 0.04)}
        ${slider("Glow", "nf-glow", nf.glowIntensity, 0, 1.5, 0.05)}
        ${slider("Audio react", "nf-audio", nf.audioReactivity, 0, 2, 0.05)}
      </div>`;
    }

    if (engine === "Motion 30" && !settings.flowLyricsEnabled) {
      return `<div class="inspector-section">
        <div class="inspector-label">Motion 30</div>
        <label class="toggle-row"><span>Auto Director</span><input type="checkbox" ${settings.autoMotionDirector !== false ? "checked" : ""} data-action="toggle-auto-motion" /></label>
        <label class="toggle-row"><span>Semantic cues</span><input type="checkbox" ${settings.semanticMotionEnabled !== false ? "checked" : ""} data-action="toggle-semantic" /></label>
        <label class="toggle-row"><span>Composition</span><select class="inspector-select" style="width:124px;padding:4px 7px;font-size:10px" data-action="motion-comp">${catalog.compositionModes.map((c) => `<option value="${escapeHtml(c)}" ${(settings.compositionMode ?? "Immersive") === c ? "selected" : ""}>${escapeHtml(c)}</option>`).join("")}</select></label>
        <label class="toggle-row"><span>Art dir</span><select class="inspector-select" style="width:124px;padding:4px 7px;font-size:10px" data-action="motion-art">${catalog.artDirectionProfiles.map((a) => `<option value="${escapeHtml(a)}" ${(settings.artDirectionProfile ?? "Auto") === a ? "selected" : ""}>${escapeHtml(a)}</option>`).join("")}</select></label>
        <label class="toggle-row"><span>Material</span><select class="inspector-select" style="width:124px;padding:4px 7px;font-size:10px" data-action="motion-mat">${catalog.motionMaterials.map((m) => `<option value="${escapeHtml(m)}" ${(settings.motionMaterial ?? "Auto") === m ? "selected" : ""}>${escapeHtml(m)}</option>`).join("")}</select></label>
        <label class="toggle-row"><span>Camera</span><select class="inspector-select" style="width:124px;padding:4px 7px;font-size:10px" data-action="motion-cam">${catalog.motionCameraModes.map((m) => `<option value="${escapeHtml(m)}" ${(settings.motionCameraMode ?? "Auto") === m ? "selected" : ""}>${escapeHtml(m)}</option>`).join("")}</select></label>
        ${slider("Speed", "motion-speed", settings.motionSpeed ?? 1, 0.35, 2.2, 0.05)}
        ${slider("Depth", "motion-depth", settings.motionDepth ?? 1, 0.2, 2, 0.1)}
        ${slider("Particles", "motion-particles", settings.motionParticleDensity ?? 1, 0.2, 2.5, 0.1)}
        ${slider("Complexity", "motion-complexity", settings.motionComplexity ?? 1, 0.2, 2, 0.1)}
        <label class="toggle-row"><span>Film grain</span><input type="checkbox" ${settings.filmGrainEnabled ? "checked" : ""} data-action="toggle-grain" /></label>
      </div>`;
    }

    if (engine !== "Presets" || settings.flowLyricsEnabled) {
      const explicitShader = typeof this.state.selectedShaderMode === "number" && this.state.selectedShaderMode >= 0;
      return `<div class="inspector-section">
        <div class="inspector-label">Stage Visuals</div>
        ${explicitShader ? slider("Shader intensity", "preset-intensity", settings.presetIntensity ?? 1, 0.3, 1.8, 0.05) : ""}
        <label class="toggle-row"><span>Film grain</span><input type="checkbox" ${settings.filmGrainEnabled ? "checked" : ""} data-action="toggle-grain" /></label>
        <div class="helper-note">Choose Presets or Motion 30 for scene-specific controls.</div>
      </div>`;
    }

    return `<div class="inspector-section">
      <div class="inspector-label">Preset Controls</div>
      <label class="toggle-row"><span>Material</span><select class="inspector-select" style="width:124px;padding:4px 7px;font-size:10px" data-action="motion-mat">${catalog.motionMaterials.map((m) => `<option value="${escapeHtml(m)}" ${(settings.motionMaterial ?? "Auto") === m ? "selected" : ""}>${escapeHtml(m)}</option>`).join("")}</select></label>
      <label class="toggle-row"><span>Camera</span><select class="inspector-select" style="width:124px;padding:4px 7px;font-size:10px" data-action="motion-cam">${catalog.motionCameraModes.map((m) => `<option value="${escapeHtml(m)}" ${(settings.motionCameraMode ?? "Auto") === m ? "selected" : ""}>${escapeHtml(m)}</option>`).join("")}</select></label>
      ${slider("Duration", "preset-duration", settings.presetDuration ?? 1, 0.4, 2.2, 0.05)}
      ${slider("Intensity", "preset-intensity", settings.presetIntensity ?? 1, 0.3, 1.8, 0.05)}
      <label class="toggle-row"><span>Auto Director</span><input type="checkbox" ${settings.autoDirectorEnabled !== false ? "checked" : ""} data-action="toggle-auto-preset" /></label>
      <label class="toggle-row"><span>Ambient particles</span><input type="checkbox" ${settings.ambientParticlesEnabled ? "checked" : ""} data-action="toggle-ambient" /></label>
      <label class="toggle-row"><span>Film grain</span><input type="checkbox" ${settings.filmGrainEnabled ? "checked" : ""} data-action="toggle-grain" /></label>
    </div>`;
  }

  private renderModal(): string {
    if (!this.state.activeModal) return "";

    if (this.state.activeModal === "diagnostics") {
      const d = this.state.diagnostics;
      const body = d
        ? `
          <div class="diag-grid">
            <div class="diag-card"><div class="diag-k">App Version</div><div class="diag-v">${escapeHtml(d.appVersion)} · uptime ${d.uptimeSecs.toFixed(1)}s</div></div>
            <div class="diag-card"><div class="diag-k">Platform</div><div class="diag-v">${escapeHtml(d.capabilities.os)} · ${d.displays.length} display(s)</div></div>
            <div class="diag-card"><div class="diag-k">Settings Persistence</div><div class="diag-v">Local app settings (${d.settingsLoadedFromDisk ? "loaded" : "defaults"})</div></div>
            <div class="diag-card"><div class="diag-k">Lyrics Cache v3</div><div class="diag-v">${d.cacheEntries} entries · ${d.cacheIsrcMappings} ISRC · local storage</div></div>
            <div class="diag-card"><div class="diag-k">Provider Engine</div><div class="diag-v">${d.providersReady ? escapeHtml(d.providerIds.join(", ")) : escapeHtml(privateErrorText(d.providerError ?? "unavailable"))}</div></div>
            <div class="diag-card"><div class="diag-k">Primary Display</div><div class="diag-v">${d.displays[0] ? `${escapeHtml(d.displays[0].name)} · ${d.displays[0].physicalWidth}×${d.displays[0].physicalHeight} @ ${Math.round(d.displays[0].scaleFactor * 100)}%` : "none"}</div></div>
          </div>
          <div class="diag-k">Host Log (${d.logs.length} entries)</div>
          <div class="log-box">
            ${d.logs.map((l) => `<div>[${escapeHtml(l.level.toUpperCase())}] [${escapeHtml(l.target)}] ${escapeHtml(privateDiagnosticText(l.message))}</div>`).join("") || "<div>No entries.</div>"}
          </div>
        `
        : `<div class="helper-note">Loading live diagnostics from Rust host…</div>`;

      return `
        <div class="modal-backdrop" data-action="close-modal">
          <div class="modal-sheet" tabindex="-1" role="dialog" aria-modal="true" aria-label="Lyrics diagnostics">
            <div class="modal-header">
              <div>
                <div class="modal-title">Lyrics Diagnostics</div>
                <div class="modal-subtitle">Local Rust host status, cache, providers, and displays. Private paths and listening history are omitted.</div>
              </div>
              <button class="icon-circle" data-action="close-modal">${icons.close(12)}</button>
            </div>
            <div class="modal-body">${body}</div>
            <div class="modal-footer">
              <button class="accent-btn is-secondary" data-action="refresh-diagnostics">Refresh</button>
              <button class="accent-btn is-secondary" data-action="clear-diagnostics">Clear log</button>
              <div style="flex:1"></div>
              <button class="accent-btn" data-action="close-modal">Done</button>
            </div>
          </div>
        </div>
      `;
    }

    if (this.state.activeModal === "folder") {
      const folder = this.folderDraft;
      if (!folder) return "";
      return `
        <div class="modal-backdrop" data-action="close-modal">
          <div class="modal-sheet" tabindex="-1" style="width:min(520px,92vw)" role="dialog" aria-modal="true" aria-label="Local lyrics folder">
            <div class="modal-header">
              <div><div class="modal-title">Local lyrics folder</div><div class="modal-subtitle">Use a directory on this computer for local lyric lookups.</div></div>
              <button class="icon-circle" data-action="close-modal" aria-label="Close folder settings" ${folder.saving ? "disabled" : ""}>${icons.close(12)}</button>
            </div>
            <div class="modal-body" style="display:grid;gap:12px">
              <label class="toggle-row" style="display:grid;gap:8px"><span>Absolute directory path</span>
                <input class="inspector-select" data-editor-field="folder" aria-label="Lyrics folder path" placeholder="C:\\Users\\You\\Music\\Lyrics" value="${escapeHtml(folder.path)}" ${folder.saving ? "readonly" : ""}>
              </label>
              <div class="helper-note">Paste the full folder path. Leave it empty to stop using a local directory. No files are moved or deleted.</div>
              ${folder.error ? `<div class="helper-note" role="alert">${escapeHtml(folder.error)}</div>` : ""}
            </div>
            <div class="modal-footer">
              <div style="flex:1"></div>
              <button class="accent-btn is-secondary" data-action="close-modal" ${folder.saving ? "disabled" : ""}>Cancel</button>
              <button class="accent-btn" data-action="folder-save" ${folder.saving ? "disabled" : ""}>${folder.saving ? "Saving…" : "Save folder"}</button>
            </div>
          </div>
        </div>
      `;
    }

    const draft = this.editorDraft;
    if (!draft) return "";
    const matching = Boolean(draft.trackIdentity && draft.trackIdentity === this.editableTrackIdentity());
    const notice = !draft.trackIdentity ? "Connect a live track to edit and save lyrics. The sample preview is read-only."
      : !matching ? "The active track changed. Cancel and reopen the editor for the current track."
      : "Edit the lyrics or timing, or paste lyrics you provide. Save applies to this track only.";
    const readonly = !draft.trackIdentity || draft.saving ? "readonly" : "";
    return `
      <div class="modal-backdrop" data-action="close-modal">
        <div class="modal-sheet" tabindex="-1" style="width:min(640px,92vw)" role="dialog" aria-modal="true" aria-label="LRC Editor">
          <div class="modal-header">
            <div>
              <div class="modal-title">LRC Editor</div>
              <div class="modal-subtitle">${escapeHtml(notice)}</div>
            </div>
            <button class="icon-circle" data-action="close-modal" aria-label="Close editor" ${draft.saving ? "disabled" : ""}>${icons.close(12)}</button>
          </div>
          <div class="modal-body" style="display:grid;gap:12px">
            <label class="toggle-row"><span>Title</span><input class="inspector-select" data-editor-field="title" aria-label="Song title" style="width:min(100%,340px)" value="${escapeHtml(draft.title)}" ${readonly}></label>
            <label class="toggle-row"><span>Artist</span><input class="inspector-select" data-editor-field="artist" aria-label="Artist" style="width:min(100%,340px)" value="${escapeHtml(draft.artist)}" ${readonly}></label>
            <textarea class="inspector-select" data-editor-field="text" aria-label="Lyrics text" spellcheck="false" style="width:100%;min-height:220px;resize:vertical;box-sizing:border-box;font-family:var(--ag-font-mono,monospace);font-size:12px;line-height:1.55;white-space:pre-wrap" ${readonly}>${escapeHtml(draft.text)}</textarea>
            <div class="helper-note">Use [mm:ss.xxx] timestamps for synchronized lyrics, or plain text for unsynchronized lyrics. Existing word timing is exported as enhanced LRC when available.</div>
            ${draft.error ? `<div class="helper-note" role="alert">${escapeHtml(draft.error)}</div>` : ""}
          </div>
          <div class="modal-footer">
            <button class="accent-btn is-secondary" data-action="editor-insert-time" ${!matching || draft.saving ? "disabled" : ""}>Insert timestamp</button>
            <div style="flex:1"></div>
            <button class="accent-btn is-secondary" data-action="close-modal" ${draft.saving ? "disabled" : ""}>Cancel</button>
            <button class="accent-btn" data-action="editor-save" ${!matching || draft.saving ? "disabled" : ""}>${draft.saving ? "Saving…" : "Save & apply"}</button>
          </div>
        </div>
      </div>
    `;
  }

  private editableTrackIdentity(): string | null {
    const playback = this.state.livePlayback;
    return playback.hasSession && playback.snapshot
      ? (playback.activeIdentity ?? playback.snapshot.sessionIdentity) || null : null;
  }

  private openLyricsEditor(importedText?: string): void {
    const playback = this.state.livePlayback;
    const presentation = this.lyricPresentation();
    const trackIdentity = this.editableTrackIdentity();
    const snapshot = trackIdentity ? playback.snapshot : null;
    this.editorDraft = {
      trackIdentity,
      title: presentation.document.title || snapshot?.title || "",
      artist: presentation.document.artist || snapshot?.artist || "",
      text: importedText ?? exportExistingLyrics(presentation.document),
      saving: false,
      error: "",
    };
    this.state.activeModal = "editor";
    this.render();
  }

  private openLyricsFolder(): void {
    this.folderDraft = { path: this.state.settings.lyricFolderPath ?? "", saving: false, error: "" };
    this.state.activeModal = "folder";
    this.render();
  }

  private async saveLyricsFolder(): Promise<void> {
    const folder = this.folderDraft;
    if (!folder || folder.saving) return;
    folder.saving = true;
    folder.error = "";
    this.render();
    try {
      const entered = folder.path.trim();
      const path = entered ? await api.validateLyricFolder(entered) : "";
      const saved = await this.persistPatch({ lyricFolderPath: path });
      if (!saved) throw new Error(this.state.statusMessage || "Could not save the lyrics directory");
      if (this.folderDraft !== folder) return;
      this.folderDraft = null;
      this.state.activeModal = null;
      this.state.statusMessage = path ? "Local lyrics folder saved" : "Local lyrics folder cleared";
    } catch (error) {
      if (this.folderDraft === folder) folder.error = privateErrorText(error);
    } finally {
      folder.saving = false;
      this.render();
    }
  }

  private chooseLyricsFile(): void {
    const identity = this.editableTrackIdentity();
    if (!identity) return;
    this.importTrackIdentity = identity;
    this.lyricImportInput.value = "";
    // The browser only grants access to a File the user actually selects.
    // This runs synchronously inside the Import button click gesture.
    this.lyricImportInput.click();
  }

  private async readSelectedLyricsFile(file: File, identity: string): Promise<void> {
    try {
      if (!/\.(lrc|txt)$/i.test(file.name)) throw new Error("Select an .lrc or .txt lyric file");
      if (file.size > 256 * 1024) throw new Error("Lyric files must be 256 KiB or smaller");
      if (identity !== this.editableTrackIdentity()) throw new Error("The active track changed; select Import again");
      const text = await file.text();
      if (!text.trim()) throw new Error("The selected lyric file is empty");
      if (identity !== this.editableTrackIdentity()) throw new Error("The active track changed; select Import again");
      // Import is only an editor draft; saving still requires Save & apply.
      this.openLyricsEditor(text);
    } catch (error) {
      this.reportActionError("Import lyrics", error);
    }
  }

  private insertEditorTimestamp(): void {
    const draft = this.editorDraft;
    if (!draft || draft.saving || !draft.trackIdentity || draft.trackIdentity !== this.editableTrackIdentity()) return;
    const field = this.root.querySelector<HTMLTextAreaElement>("[data-editor-field='text']");
    if (!field) return;
    const caret = field.selectionStart;
    const lineStart = caret <= 0 ? 0 : field.value.lastIndexOf("\n", caret - 1) + 1;
    const old = field.value.slice(lineStart).match(/^\[\d{1,3}:\d{2}(?:\.\d{1,3})?\]/)?.[0] ?? "";
    const stamp = "[" + lrcTimestamp(this.playbackClock.position()) + "]";
    const before = field.value.slice(0, lineStart);
    const after = field.value.slice(lineStart + old.length);
    draft.text = before + stamp + after;
    draft.error = "";
    field.value = draft.text;
    field.focus({ preventScroll: true });
    field.setSelectionRange(before.length + stamp.length, before.length + stamp.length);
  }

  private async saveLyricsEditor(): Promise<void> {
    const draft = this.editorDraft;
    if (!draft || draft.saving || !draft.trackIdentity) return;
    if (draft.trackIdentity !== this.editableTrackIdentity()) {
      draft.error = "The active track changed. Cancel and reopen the editor.";
      this.render();
      return;
    }
    if (!draft.text.trim()) {
      draft.error = "Enter lyrics before saving.";
      this.render();
      return;
    }
    draft.saving = true;
    draft.error = "";
    this.render();
    try {
      const next = await api.saveEditedLyrics(draft.trackIdentity, draft.title, draft.artist, draft.text);
      // An async save or emitted lyric update may race with a track change.
      // Do not apply the old track's returned lyrics to a newer track.
      if (this.editorDraft !== draft) return;
      if (draft.trackIdentity !== this.editableTrackIdentity() || next.trackIdentity !== draft.trackIdentity) {
        draft.error = "The track changed while saving. Reopen the editor to work on the current track.";
        return;
      }
      this.state.liveLyrics = next;
      this.state.activeModal = null;
      this.editorDraft = null;
      this.state.statusMessage = "Custom lyrics saved";
    } catch (error) {
      if (this.editorDraft === draft) draft.error = privateErrorText(error);
    } finally {
      draft.saving = false;
      this.render();
    }
  }

  private clearStudioHudTimer(): void {
    if (this.studioHudTimer !== null) window.clearTimeout(this.studioHudTimer);
    this.studioHudTimer = null;
  }

  private applyStudioHud(): void {
    const shell = this.root.querySelector<HTMLElement>(".studio-root");
    if (!shell) return;
    shell.dataset.studioFullscreen = String(this.studioHudFullscreen);
    shell.dataset.studioHud = this.studioHudVisible ? "visible" : "hidden";
    // Inert is removed synchronously before Tab's native focus navigation.
    // It doesn't change layout; the separate CSS visibility transition fades
    // the same stable positions while preventing clicks in the idle state.
    for (const chrome of shell.querySelectorAll<HTMLElement>(".studio-header, .stage-footer, .studio-dock")) {
      chrome.inert = this.studioHudFullscreen && !this.studioHudVisible;
    }
  }

  private studioHudHeld(): boolean {
    if (this.state.sidebarOverride || this.state.inspectorOverride ||
        this.state.themeMenuOpen || this.state.activeModal ||
        this.interactionPointer !== null || this.fullscreenActionPending) return true;
    const focused = document.activeElement;
    return this.studioHudKeyboard && focused instanceof HTMLElement &&
      focused.matches(":focus-visible") &&
      !!focused.closest(".studio-header, .stage-footer, .studio-dock") &&
      this.root.contains(focused);
  }

  private scheduleStudioHudHide(): void {
    if (this.studioHudTimer !== null || !this.studioHudFullscreen) return;
    this.studioHudTimer = window.setTimeout(() => {
      this.studioHudTimer = null;
      if (!this.studioHudFullscreen) return;
      const now = performance.now();
      if (this.studioHudHeld()) {
        // Active controls, open drawers or intentional keyboard focus are
        // not idle. Check again without rebuilding the stage or controls.
        this.studioHudDeadline = now + 3200;
        this.scheduleStudioHudHide();
      } else if (now < this.studioHudDeadline) {
        this.scheduleStudioHudHide();
      } else {
        const focused = document.activeElement;
        if (focused instanceof HTMLElement && this.root.contains(focused) &&
            focused.closest(".studio-header, .stage-footer, .studio-dock")) focused.blur();
        this.studioHudVisible = false;
        this.applyStudioHud();
      }
    }, Math.max(1, this.studioHudDeadline - performance.now()));
  }

  private wakeStudioHud(): void {
    if (!this.studioHudFullscreen) return;
    this.studioHudDeadline = performance.now() + 3200;
    if (!this.studioHudVisible) {
      this.studioHudVisible = true;
      this.applyStudioHud();
    }
    this.scheduleStudioHudHide();
  }

  private syncStudioHud(): void {
    const fullscreen = !!this.state.windows.studioFullscreen;
    if (fullscreen !== this.studioHudFullscreen) {
      this.clearStudioHudTimer();
      this.studioHudFullscreen = fullscreen;
      this.studioHudVisible = true;
      this.studioHudKeyboard = false;
      this.applyStudioHud();
      if (fullscreen) this.wakeStudioHud();
    } else if (fullscreen && this.studioHudHeld() && !this.studioHudVisible) {
      this.wakeStudioHud();
    }
  }

  private render(): void {
    this.syncStudioHud();
    if (this.interactionPointer !== null) {
      this.deferredRender = true;
      return;
    }
    this.deferredRender = false;
    this.state.samplePreviewPosition = this.previewClock.position();
    const editorFields = Array.from(this.root.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>("[data-editor-field]"));
    const editorCaret = editorFields.map(field => ({
      name: field.dataset.editorField,
      focused: field === document.activeElement,
      start: field.selectionStart, end: field.selectionEnd, scroll: field.scrollTop,
    }));
    const scrollSelectors = [".sidebar-scroll", ".inspector-scroll", ".gallery-cards", ".engine-strip", ".timeline-box"];
    const scrollPositions = scrollSelectors.map(selector => {
      const el = this.root.querySelector<HTMLElement>(selector);
      return { selector, top: el?.scrollTop ?? 0, left: el?.scrollLeft ?? 0 };
    });
    const sidebarOpen = this.state.sidebarOverride;
    const inspectorOpen = this.state.inspectorOverride;
    const immersive = this.state.studioView === "immersive";
    const focused = document.activeElement instanceof HTMLElement && this.root.contains(document.activeElement)
      ? document.activeElement : null;
    const focusedAction = focused?.dataset.action;
    const focusedData = focusedAction ? { ...focused?.dataset } : null;
    const focusedOccurrence = focusedAction ? Array.from(this.root.querySelectorAll<HTMLElement>("[data-action]"))
      .filter(el => el.dataset.action === focusedAction && Object.keys(focusedData ?? {}).every(key => el.dataset[key] === focusedData?.[key])).indexOf(focused!) : -1;
    const previousStyleDetailsOpen = this.root.querySelector<HTMLDetailsElement>(".style-list-details")?.open ?? false;
    const previousModal = !!this.root.querySelector(".modal-sheet");
    const focusedSummary = !!focused?.matches(".style-list-details > summary");
    const previousStage = this.root.querySelector<HTMLElement>(".stage-frame");
    const { title, subtitle } = this.headerCopy();
    const { settings, bootstrap, samplePreviewPosition, samplePreviewPlaying, livePlayback } = this.state;
    const currentTheme = settings.appTheme ?? "Midnight";
    const roomBackdrop = (settings.backgroundSourceMode ?? "Original Image") === "Original Image" &&
      (settings.backgroundMotionMode ?? "Subtle Movement") === "Subtle Movement" &&
      (settings.backgroundPosition ?? "Center") === "Center" &&
      Math.abs((settings.backgroundBlur ?? 0)) < .001 &&
      Math.abs((settings.backgroundDarkness ?? .38) - .38) < .001 &&
      Math.abs((settings.backgroundOpacity ?? 1) - 1) < .001 ? "default" : "custom";
    const snap = livePlayback.hasSession ? livePlayback.snapshot : null;
    const trackTitle = snap?.title ?? bootstrap.sampleLyrics.title;
    const trackArtist = snap?.artist ?? bootstrap.sampleLyrics.artist;
    const sourceLabel = snap?.playerLabel ?? "Sample preview";
    const isPlaying = livePlayback.hasSession ? livePlayback.isPlaying : samplePreviewPlaying;
    const duration = livePlayback.hasSession ? Math.max(1, livePlayback.durationSecs) : bootstrap.sampleLoopDurationSecs;
    const currentPosition = livePlayback.hasSession ? this.playbackClock.position() : samplePreviewPosition;
    const presentation = this.lyricPresentation();
    const timing = presentation.mode === "unavailable" ? null : presentation.document.timing;
    const lyricStatus = timing === "word" ? "Word synced" : timing === "line" ? "Line synced" : timing === "plain" ? "Unsynchronized lyrics" : "Lyrics unavailable";
    const statusLabel = livePlayback.error ? privateErrorText(livePlayback.error) : (
      this.state.statusMessage.toLowerCase().includes("fail") || this.state.statusMessage.toLowerCase().includes("error")
        ? this.state.statusMessage : snap ? `${sourceLabel} connected` : livePlayback.monitoringEnabled ? "Waiting for player" : "Sample preview"
    );
    const cover = (small = false) => validEmbeddedArtwork(snap?.artworkDataUrl)
      ? `<img class="${small ? "dock-art" : "studio-cover-image"}" src="${escapeHtml(snap!.artworkDataUrl!)}" alt="" />`
      : `<div class="${small ? "dock-art" : "studio-cover-placeholder"}" aria-hidden="true">${icons.logo(small ? 22 : 64)}</div>`;

    const themeMenuHtml = this.state.themeMenuOpen
      ? `
        <div class="theme-popover">
          ${bootstrap.catalog.themes
            .map(
              (t) => `
                <button class="theme-option" data-action="set-theme" data-theme-id="${escapeHtml(t.id)}">
                  <span>${escapeHtml(t.id)}</span>
                  ${currentTheme === t.id ? icons.check(12) : ""}
                </button>
              `,
            )
            .join("")}
        </div>
      `
      : "";

    const layout = document.createElement("template");
    layout.innerHTML = `
      <div class="studio-root" data-studio-view="${this.state.studioView}" data-room-backdrop="${roomBackdrop}" data-studio-fullscreen="${this.studioHudFullscreen}" data-studio-hud="${this.studioHudVisible ? "visible" : "hidden"}">
        <main class="studio-main" ${sidebarOpen || inspectorOpen || this.state.activeModal ? "inert" : ""}>
          <header class="studio-header">
            <div class="studio-brand">
              <div class="brand-logo">${icons.logo(23)}</div>
              <div><div class="brand-title">afterglow</div><div class="brand-subtitle">STUDIO</div></div>
            </div>
            <nav class="studio-nav" aria-label="Studio views">
              <button class="${!immersive ? "is-active" : ""}" data-action="show-listening" aria-pressed="${!immersive}">Listening room</button>
              <button class="${immersive ? "is-active" : ""}" data-action="toggle-immersive" aria-pressed="${immersive}" title="Immersive listening view">Cinema</button>
              <button class="${sidebarOpen ? "is-active" : ""}" data-action="toggle-sidebar" aria-expanded="${sidebarOpen}" aria-controls="studio-library">Style library</button>
            </nav>
            <div class="header-spacer"></div>
            <div class="status-pill" title="${escapeHtml(this.state.statusMessage)}">
              <span class="status-dot ${snap || isPlaying ? "is-ready" : ""}"></span>
              <span class="status-pill-text">${escapeHtml(statusLabel)}</span>
            </div>
            <button class="studio-style-button ${sidebarOpen ? "is-on" : ""}" data-action="open-library" aria-expanded="${sidebarOpen}" aria-controls="studio-library" title="${escapeHtml(subtitle)}">${icons.flow(15)}<span>${escapeHtml(title)}</span>${icons.chevronDown(12)}</button>
            <button class="studio-mode-button icon-circle ${inspectorOpen ? "is-on" : ""}" data-action="toggle-inspector" aria-expanded="${inspectorOpen}" aria-controls="studio-controls" title="Tune controls" aria-label="Tune controls">${icons.sliders(16)}</button>
          </header>
          <div class="workspace-body hybrid-workspace">
            <section class="studio-artwork" aria-label="Now playing" ${immersive ? "hidden" : ""}>
              <div class="studio-cover">${cover()}</div>
              <div class="studio-track-meta">
                <h1 class="studio-track-title" title="${escapeHtml(trackTitle)}">${escapeHtml(trackTitle)}</h1>
                <p class="studio-track-artist" title="${escapeHtml(trackArtist)}">${escapeHtml(trackArtist)}</p>
                <p class="studio-track-source">${escapeHtml(sourceLabel)}</p>
              </div>
            </section>
            <div class="center-column">
              <div class="stage-heading"><span class="stage-heading-title">${immersive ? escapeHtml(title) : "Live lyrics"}</span><span class="stage-timing"><span class="status-dot ${timing === "word" || timing === "line" ? "is-ready" : ""}"></span>${escapeHtml(lyricStatus)}</span></div>
              <section class="stage-frame" aria-label="Animated lyrics"></section>
              <div class="stage-footer">
                <button class="stage-chip" data-action="open-stage-library" aria-controls="studio-library" aria-expanded="${sidebarOpen}" title="Choose lyric animation">${icons.sparkles(13)} ${escapeHtml(title)} style</button>
                <button class="stage-chip" data-action="open-sync-controls" aria-controls="studio-controls" aria-expanded="${inspectorOpen}" title="Adjust track timing">${icons.disc(13)} Sync offset</button>
                <span class="stage-caption">${settings.matchArtwork ? "Auto-matched to artwork" : escapeHtml(subtitle)}</span>
              </div>
            </div>
          </div>
          <footer class="transport studio-dock">
            <div class="dock-track">
              ${cover(true)}
              <div class="dock-track-meta">
                <span class="dock-playback-label">${snap ? "Live playback" : "Sample preview"}</span>
                <span class="dock-track-title">${escapeHtml(trackTitle)}</span>
                <span class="dock-track-artist">${escapeHtml(trackArtist)}</span>
                <span class="dock-track-source"><span class="status-dot ${snap ? "is-ready" : ""}"></span>${escapeHtml(snap ? sourceLabel + " · Connected" : "Sample preview")}</span>
              </div>
            </div>
            <div class="dock-playback">
              <div class="transport-row">
                <button class="dock-control" data-action="player-prev" title="Previous track" aria-label="Previous track" ${snap?.canPrevious ? "" : "disabled"}><svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><rect x="4" y="5" width="2" height="14" rx="1"/><path d="M19 5 8 12l11 7z"/></svg></button>
                <button class="transport-play" data-action="${livePlayback.hasSession ? "player-toggle" : "toggle-preview"}" title="Play / Pause" aria-label="${isPlaying ? "Pause" : "Play"}">${isPlaying ? icons.pause(20) : icons.play(20)}</button>
                <button class="dock-control" data-action="player-next" title="Next track" aria-label="Next track" ${snap?.canNext ? "" : "disabled"}><svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><rect x="18" y="5" width="2" height="14" rx="1"/><path d="M5 5l11 7-11 7z"/></svg></button>
              </div>
              <div class="dock-timeline">
                <span class="transport-time" data-bind="time-current">${formatTime(currentPosition)}</span>
                <input type="range" class="scrubber" data-bind="scrubber" min="0" max="${duration}" step="0.05" value="${currentPosition}" style="--scrub-progress:${scrubProgress(currentPosition, duration)}" data-action="scrub-preview" ${livePlayback.hasSession && !snap?.canSeek ? "disabled" : ""} aria-label="Playback position" />
                <span class="transport-time">${formatTime(duration)}</span>
              </div>
            </div>
            <div class="dock-actions">
              <button class="dock-action" data-action="open-lyrics-controls" aria-controls="studio-controls" aria-expanded="${inspectorOpen}" title="Lyrics timeline and editor" aria-label="Lyrics controls">${icons.flow(18)}<span>Lyrics</span></button>
              <button class="dock-action ${this.state.windows.floatingOpen ? "is-accent" : ""}" data-action="toggle-floating" title="${this.state.windows.floatingOpen ? "Close floating lyrics window" : "Open floating lyrics window"}" aria-pressed="${this.state.windows.floatingOpen}">${icons.pip(18)}<span>Float</span></button>
              <button class="dock-action ${settings.overlayEnabled ? "is-accent" : ""}" data-action="toggle-overlay-quick" title="Toggle desktop lyrics overlay" aria-pressed="${settings.overlayEnabled}">${icons.layers(18)}<span>Overlay</span></button>
              <button class="dock-action ${this.state.windows.studioFullscreen || this.state.windows.cinemaOpen ? "is-accent" : ""}" data-action="toggle-cinema" title="${this.state.windows.studioFullscreen || this.state.windows.cinemaOpen ? "Exit fullscreen" : immersive ? "Enter fullscreen Cinema (Esc to exit)" : "Enter fullscreen Listening Room (Esc to exit)"}" aria-pressed="${!!this.state.windows.studioFullscreen || this.state.windows.cinemaOpen}">${icons.fullscreen(18)}<span>Fullscreen</span></button>
            </div>
          </footer>
        </main>
        ${this.renderSidebar(!sidebarOpen)}
        ${this.renderInspector(!inspectorOpen, themeMenuHtml)}
        ${sidebarOpen || inspectorOpen ? `<div class="drawer-backdrop" data-action="close-drawers" aria-hidden="true"></div>` : ""}
        ${this.renderModal()}
      </div>
    `;
    // Keep the live stage subtree and canvas/context from the previous UI.
    // UI-only layout changes don't create another host or playback clock.
    const placeholder = layout.content.querySelector(".stage-frame");
    if (previousStage && placeholder) placeholder.replaceWith(previousStage);
    this.root.replaceChildren(layout.content);
    this.applyStudioHud();
    this.applyArtworkShell();
    const details = this.root.querySelector<HTMLDetailsElement>(".style-list-details");
    if (details) details.open = previousStyleDetailsOpen;

    this.timelineRows = Array.from(this.root.querySelectorAll<HTMLElement>("[data-bind='timeline'] .timeline-line"));
    const activeIndex = this.timelineRows.findIndex(row => row.classList.contains("is-active"));
    this.timelineActiveIndex = activeIndex < 0 ? null : activeIndex;
    this.bindEvents();
    for (const caret of editorCaret) {
      const field = this.root.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[data-editor-field='${caret.name}']`);
      if (!field) continue;
      field.scrollTop = caret.scroll;
      if (caret.start !== null && caret.end !== null) field.setSelectionRange(caret.start, caret.end);
      if (caret.focused) field.focus({ preventScroll: true });
    }
    this.root.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>("[data-editor-field]").forEach(field => {
      field.addEventListener("input", () => {
        const key = field.dataset.editorField;
        if (key === "folder") {
          if (this.folderDraft && !this.folderDraft.saving) this.folderDraft.path = field.value;
          return;
        }
        const draft = this.editorDraft;
        if (!draft || draft.saving) return;
        if (key === "title" || key === "artist" || key === "text") draft[key] = field.value;
      });
    });
    for (const scroll of scrollPositions) {
      const el = this.root.querySelector<HTMLElement>(scroll.selector);
      if (el) { el.scrollTop = scroll.top; el.scrollLeft = scroll.left; }
    }
    let requestedFocus = this.focusAfterRender;
    this.focusAfterRender = null;
    const modal = this.root.querySelector<HTMLElement>(".modal-sheet");
    if (modal && !previousModal) requestedFocus = ".modal-sheet [data-action='close-modal']";
    if (!modal && previousModal && this.modalReturnFocus) {
      requestedFocus = this.modalReturnFocus;
      this.modalReturnFocus = null;
    }
    if (requestedFocus) {
      const target = this.root.querySelector<HTMLElement>(requestedFocus);
      if (target && !target.closest("[inert], [hidden]") && !(target instanceof HTMLButtonElement && target.disabled)) target.focus({ preventScroll: true });
      else if (modal) modal.focus({ preventScroll: true });
    } else if (focusedData && focusedOccurrence >= 0 && !editorCaret.some(caret => caret.focused)) {
      const candidates = Array.from(this.root.querySelectorAll<HTMLElement>("[data-action]")).filter(el =>
        Object.keys(focusedData).every(key => el.dataset[key] === focusedData[key]));
      const candidate = candidates[focusedOccurrence];
      if (candidate && !candidate.closest("[hidden], [inert]")) candidate.focus({ preventScroll: true });
    } else if (focusedSummary && sidebarOpen && !modal) {
      this.root.querySelector<HTMLElement>(".style-list-details > summary")?.focus({ preventScroll: true });
    }
    if (this.pendingLyricsScroll) {
      const target = this.pendingLyricsScroll === "lyrics" ? "#studio-lyrics-controls" : "#studio-sync-controls";
      this.pendingLyricsScroll = null;
      this.root.querySelector(target)?.scrollIntoView({ block: "start", behavior: "auto" });
    }
    // DOM controls must already be clickable even if a particular visual,
    // shader or graphics driver throws while attaching or drawing the stage.
    this.updateStageSafely();
  }

  private updateStageSafely(): void {
    try {
      this.stageHost.setShaderOverride(this.state.selectedShaderMode);
      const stageEl = this.root.querySelector<HTMLElement>(".stage-frame");
      if (stageEl) {
        this.stageHost.attachTo(stageEl);
        this.stageHost.renderFrame(this.buildStageFrameInput());
      }
    } catch (error) {
      const detail = privateErrorText(error);
      this.reportStageDiagnostic("frame-error", { detail });
      const status = this.root.querySelector<HTMLElement>(".status-pill-text");
      if (status) status.textContent = "Visual error — choose another style";
      console.warn("Afterglow Studio stage draw failed");
    }
  }

  private bindEvents(): void {
    this.root.querySelectorAll<HTMLElement>("[data-action]").forEach((el) => {
      const action = el.dataset.action;
      if (!action) return;

      if (el instanceof HTMLInputElement && action === "scrub-preview") {
        el.addEventListener("input", () => {
          const val = parseFloat(el.value) || 0;
          el.style.setProperty("--scrub-progress", scrubProgress(val, Number(el.max)));
          if (!this.state.livePlayback.hasSession) {
            this.state.samplePreviewPosition = val;
            this.previewClock.set({ playing: this.state.samplePreviewPlaying, positionSecs: val });
            this.updatePreviewDomOnly();
          }
        });
        el.addEventListener("change", () => {
          const val = parseFloat(el.value) || 0;
          if (this.state.livePlayback.hasSession) {
            this.playbackClock.markDiscontinuity();
            void api.playerSeek(val).catch(err => this.reportActionError("Seek", err));
          } else {
            void api.updatePreviewState({
              playing: this.state.samplePreviewPlaying,
              positionSecs: val,
            }).catch(err => this.reportActionError("Sample seek", err));
          }
        });
        return;
      }

      if (el instanceof HTMLInputElement && action === "track-offset") {
        el.addEventListener("change", () => {
          const val = parseFloat(el.value) || 0;
          this.playbackClock.markDiscontinuity();
          void api.updateTrackOffset(val).catch(err => this.reportActionError("Track offset", err));
        });
        return;
      }

      if (el instanceof HTMLSelectElement) {
        el.addEventListener("change", () => {
          if (action === "select-player") this.persistPatch({ selectedPlayer: el.value });
          if (action === "select-placement") this.persistPatch({ overlayPlacement: el.value });
          if (action === "select-audio-device") {
            this.state.selectedAudioDeviceId = el.value;
            if (this.state.audioStatus.capturing) {
              void api.startAudioCapture(el.value || null).then((s) => {
                this.state.audioStatus = s;
                this.render();
              }).catch(err => this.reportActionError("Audio device", err));
            }
          }
          if (action === "select-shader") {
            const v = parseInt(el.value, 10);
            this.state.selectedShaderMode = v === -2 ? undefined : v < 0 ? null : v;
            // The inspector exposes shader intensity only for a real shader.
            this.render();
          }
          if (action === "kt-weight" && this.state.settings.kineticTypography) {
            this.persistPatch({ kineticTypography: { ...this.state.settings.kineticTypography, fontWeight: el.value } });
          }
          if (action === "nf-cards" && this.state.settings.notificationFlow) {
            this.persistPatch({ notificationFlow: { ...this.state.settings.notificationFlow, visibleCards: parseInt(el.value, 10) || 3 } });
          }
          if (action === "bg-source") this.persistPatch({ backgroundSourceMode: el.value });
          if (action === "bg-motion") this.persistPatch({ backgroundMotionMode: el.value });
          if (action === "bg-position") this.persistPatch({ backgroundPosition: el.value });
          if (action === "motion-comp") this.persistPatch({ compositionMode: el.value });
          if (action === "motion-art") this.persistPatch({ artDirectionProfile: el.value });
          if (action === "motion-mat") this.persistPatch({ motionMaterial: el.value });
          if (action === "motion-cam") this.persistPatch({ motionCameraMode: el.value });
        });
        return;
      }

      if (el instanceof HTMLInputElement && el.type === "range" && action.startsWith("bg-")) {
        el.addEventListener("change", () => {
          const value = Number(el.value);
          if (!Number.isFinite(value)) return;
          if (action === "bg-blur") this.persistPatch({ backgroundBlur: value });
          if (action === "bg-darkness") this.persistPatch({ backgroundDarkness: value });
          if (action === "bg-opacity") this.persistPatch({ backgroundOpacity: value });
        });
        return;
      }
      if (el instanceof HTMLInputElement && el.type === "range" && action.startsWith("kt-")) {
        el.addEventListener("change", () => {
          const cur = this.state.settings.kineticTypography;
          if (!cur) return;
          const v = parseFloat(el.value) || 0;
          if (action === "kt-size") this.persistPatch({ kineticTypography: { ...cur, fontSizeScale: v } });
          if (action === "kt-letter") this.persistPatch({ kineticTypography: { ...cur, letterSpacing: v } });
          if (action === "kt-word") this.persistPatch({ kineticTypography: { ...cur, wordSpacing: v } });
          if (action === "kt-speed") this.persistPatch({ kineticTypography: { ...cur, animationSpeed: v } });
          if (action === "kt-duration") this.persistPatch({ kineticTypography: { ...cur, animationDuration: v } });
          if (action === "kt-blur") this.persistPatch({ kineticTypography: { ...cur, blurIntensity: v } });
          if (action === "kt-glow") this.persistPatch({ kineticTypography: { ...cur, glowIntensity: v } });
          if (action === "kt-audio") this.persistPatch({ kineticTypography: { ...cur, audioReactivity: v } });
        });
        return;
      }

      if (el instanceof HTMLInputElement && el.type === "range" && action.startsWith("nf-")) {
        el.addEventListener("change", () => {
          const cur = this.state.settings.notificationFlow;
          if (!cur) return;
          const v = parseFloat(el.value) || 0;
          if (action === "nf-width") this.persistPatch({ notificationFlow: { ...cur, cardWidthScale: v } });
          if (action === "nf-height") this.persistPatch({ notificationFlow: { ...cur, cardHeightScale: v } });
          if (action === "nf-radius") this.persistPatch({ notificationFlow: { ...cur, cornerRadius: v } });
          if (action === "nf-tint") this.persistPatch({ notificationFlow: { ...cur, glassTransparency: v } });
          if (action === "nf-border") this.persistPatch({ notificationFlow: { ...cur, borderIntensity: v } });
          if (action === "nf-glow") this.persistPatch({ notificationFlow: { ...cur, glowIntensity: v } });
          if (action === "nf-audio") this.persistPatch({ notificationFlow: { ...cur, audioReactivity: v } });
        });
        return;
      }

      if (el instanceof HTMLInputElement && el.type === "range" && (action.startsWith("motion-") || action.startsWith("preset-"))) {
        el.addEventListener("change", () => {
          const v = parseFloat(el.value) || 1;
          if (action === "motion-speed") this.persistPatch({ motionSpeed: v });
          if (action === "motion-depth") this.persistPatch({ motionDepth: v });
          if (action === "motion-particles") this.persistPatch({ motionParticleDensity: v });
          if (action === "motion-complexity") this.persistPatch({ motionComplexity: v });
          if (action === "preset-duration") this.persistPatch({ presetDuration: v });
          if (action === "preset-intensity") this.persistPatch({ presetIntensity: v });
        });
        return;
      }

      if (el instanceof HTMLInputElement && el.type === "checkbox") {
        el.addEventListener("change", () => {
          if (action === "toggle-overlay") this.persistPatch({ overlayEnabled: el.checked });
          if (action === "toggle-match-artwork") this.persistPatch({ matchArtwork: el.checked });
          if (action === "toggle-awake") this.persistPatch({ keepAwake: el.checked });
          if (action === "toggle-grain") this.persistPatch({ filmGrainEnabled: el.checked });
          if (action === "toggle-auto-motion") this.persistPatch({ autoMotionDirector: el.checked });
          if (action === "toggle-semantic") this.persistPatch({ semanticMotionEnabled: el.checked });
          if (action === "toggle-auto-preset") this.persistPatch({ autoDirectorEnabled: el.checked });
          if (action === "toggle-ambient") this.persistPatch({ ambientParticlesEnabled: el.checked });
          if (action === "kt-highlight" && this.state.settings.kineticTypography) {
            this.persistPatch({ kineticTypography: { ...this.state.settings.kineticTypography, wordHighlightEnabled: el.checked } });
          }
        });
        return;
      }

      el.addEventListener("click", (ev) => {
        if (action === "close-modal" && ev.target !== ev.currentTarget && !el.classList.contains("icon-circle") && !el.classList.contains("accent-btn")) {
          return;
        }
        void this.handleClick(action, el.dataset, el).catch(err => this.reportActionError(action, err));
      });
    });
  }

  private reportActionError(action: string, error: unknown): void {
    this.state.statusMessage = privateActionError(action, error);
    this.render();
  }

  private closeDrawers(): void {
    this.pendingLyricsScroll = null;
    this.state.sidebarOverride = false;
    this.state.inspectorOverride = false;
    this.state.themeMenuOpen = false;
    this.focusAfterRender = this.drawerReturnFocus;
    this.render();
  }

  private async changeStudioFullscreen(fullscreen: boolean): Promise<void> {
    if (this.fullscreenActionPending) return;
    this.fullscreenActionPending = true;
    this.studioFullscreenPending = fullscreen;
    try {
      this.state.windows = await api.setStudioFullscreen(fullscreen);
      this.focusAfterRender = "[data-action='toggle-cinema']";
      this.render();
    } catch (err) {
      this.state.statusMessage = `Fullscreen error: ${privateErrorText(err)}`;
      // The native operation may have partially completed even if its
      // acknowledgement hit a timeout. Reconcile state before the next click.
      try { this.state.windows = await api.getWindowState(); } catch { /* keep last confirmed state */ }
      this.render();
    } finally {
      this.studioFullscreenPending = null;
      this.fullscreenActionPending = false;
      const exit = this.exitStudioFullscreenAfterPending;
      this.exitStudioFullscreenAfterPending = false;
      if (exit && this.state.windows.studioFullscreen) void this.changeStudioFullscreen(false);
    }
  }

  private async toggleFullscreen(): Promise<void> {
    if (this.fullscreenActionPending) return;
    if (this.state.windows.studioFullscreen) {
      await this.changeStudioFullscreen(false);
      return;
    }
    if (!this.state.windows.cinemaOpen && this.state.studioView === "listening") {
      await this.changeStudioFullscreen(true);
      return;
    }
    // Cinema selected before fullscreen keeps the established separate
    // fullscreen visualizer (HUD, keyboard controls and native close).
    this.fullscreenActionPending = true;
    try {
      this.state.windows = await api.toggleCinemaWindow();
      this.render();
    } catch (err) {
      this.state.statusMessage = `Cinema window error: ${privateErrorText(err)}`;
      this.render();
    } finally {
      this.fullscreenActionPending = false;
    }
  }

  private setStudioView(view: "listening" | "immersive"): void {
    this.state.studioView = view;
    this.pendingLyricsScroll = null;
    this.state.sidebarOverride = false;
    this.state.inspectorOverride = false;
    this.state.themeMenuOpen = false;
    this.focusAfterRender = view === "listening" ? "[data-action='show-listening']" : "[data-action='toggle-immersive']";
    this.render();
  }

  private openDrawer(which: "library" | "controls", source: HTMLElement | undefined, scroll: "lyrics" | "sync" | null = null): void {
    const current = source?.dataset.action;
    if (current) {
      // The two style shortcuts share one action. Keep focus restoration precise.
      this.drawerReturnFocus = source?.closest(".stage-footer")
        ? ".stage-footer [data-action='" + current + "']"
        : ".studio-main [data-action='" + current + "']";
    }
    this.state.sidebarOverride = which === "library";
    this.state.inspectorOverride = which === "controls";
    this.state.themeMenuOpen = false;
    this.pendingLyricsScroll = scroll;
    this.focusAfterRender = which === "library" ? "#studio-library [data-action='close-sidebar']" : "#studio-controls [data-action='close-inspector']";
    this.render();
  }

  private async handleClick(action: string, data: DOMStringMap, source?: HTMLElement): Promise<void> {
    if (source && ["open-editor", "open-folder", "import-lyrics", "open-diagnostics"].includes(action)) {
      this.modalReturnFocus = "#studio-controls [data-action='" + action + "']";
    }
    switch (action) {
      case "show-listening":
        this.setStudioView("listening");
        break;
      case "toggle-immersive":
        this.setStudioView("immersive");
        break;
      case "toggle-sidebar":
      case "open-library":
      case "open-stage-library":
        if (this.state.sidebarOverride && source?.closest(".studio-header")) this.closeDrawers();
        else this.openDrawer("library", source);
        break;
      case "toggle-inspector":
        if (this.state.inspectorOverride) this.closeDrawers();
        else this.openDrawer("controls", source);
        break;
      case "open-lyrics-controls":
        this.openDrawer("controls", source, "lyrics");
        break;
      case "open-sync-controls":
        this.openDrawer("controls", source, "sync");
        break;
      case "close-sidebar":
      case "close-inspector":
      case "close-drawers":
        this.closeDrawers();
        break;
      case "toggle-overlay-quick":
        await this.persistPatch({ overlayEnabled: !this.state.settings.overlayEnabled });
        break;
      case "toggle-theme-menu":
        this.state.themeMenuOpen = !this.state.themeMenuOpen;
        this.render();
        break;
      case "set-theme":
        this.state.themeMenuOpen = false;
        if (data.themeId) await this.persistPatch({ appTheme: data.themeId });
        break;
      case "toggle-flow": {
        const current = this.state.settings;
        const enabled = (current.activeExperience ?? "Engines") === "Engines" &&
          (Boolean(current.flowLyricsEnabled) || current.selectedEngine === "Flow");
        await this.persistPatch({
          activeExperience: "Engines",
          flowLyricsEnabled: !enabled,
          ...(enabled && current.selectedEngine === "Flow" ? { selectedEngine: "Kinetic" } : {}),
        });
        break;
      }
      case "toggle-gallery":
        this.state.galleryCollapsed = !this.state.galleryCollapsed;
        this.render();
        break;
      case "select-style":
        if (data.style) {
          await this.persistPatch({
            activeExperience: "Engines",
            flowLyricsEnabled: false,
            selectedEngine: "Kinetic",
            selectedStyle: data.style,
          });
        }
        break;
      case "select-engine":
        if (data.engine) {
          await this.persistPatch({
            activeExperience: "Engines",
            flowLyricsEnabled: data.engine === "Flow",
            selectedEngine: data.engine,
          });
        }
        break;
      case "select-experience":
        if (data.exp) {
          await this.persistPatch({
            activeExperience: data.exp,
            flowLyricsEnabled: false,
          });
        }
        break;
      case "select-preset":
        if (data.id) await this.persistPatch({ selectedPreset: data.id, autoDirectorEnabled: false });
        break;
      case "select-motion-system":
        if (data.id) {
          await this.persistPatch({ selectedMotionSystem: data.id, autoMotionDirector: false });
        }
        break;
      case "select-kinetic-preset":
        if (data.id && this.state.settings.kineticTypography) {
          await this.persistPatch({
            kineticTypography: { ...this.state.settings.kineticTypography, activePreset: data.id },
          });
        }
        break;
      case "select-nf-bg":
        if (data.id && this.state.settings.notificationFlow) {
          await this.persistPatch({
            notificationFlow: { ...this.state.settings.notificationFlow, backgroundStyle: data.id },
          });
        }
        break;
      case "toggle-pin": {
        const cur = new Set(this.state.settings.pinnedStyles);
        const s = this.state.settings.selectedStyle;
        if (cur.has(s)) cur.delete(s);
        else cur.add(s);
        await this.persistPatch({ pinnedStyles: Array.from(cur) });
        break;
      }
      case "toggle-floating":
        try {
          this.state.windows = await api.toggleFloatingWindow();
          this.render();
        } catch (err) {
          this.state.statusMessage = `Floating window error: ${privateErrorText(err)}`;
          this.render();
        }
        break;
      case "toggle-cinema":
        await this.toggleFullscreen();
        break;
      case "toggle-monitoring":
        await api.togglePlayerMonitoring();
        break;
      case "toggle-audio":
        if (this.state.audioStatus.capturing) {
          this.state.audioStatus = await api.stopAudioCapture();
        } else {
          this.state.audioStatus = await api.startAudioCapture(
            this.state.selectedAudioDeviceId || null,
          );
        }
        this.render();
        break;
      case "player-prev":
        await api.playerPrevious();
        break;
      case "player-toggle":
        await api.playerPlayPause();
        break;
      case "player-next":
        await api.playerNext();
        break;
      case "player-refresh":
        await api.refreshPlayer();
        break;
      case "retry-lyrics":
        await api.retryLyricsLookup(true);
        break;
      case "toggle-preview":
        await this.toggleSamplePreview();
        break;
      case "seek-line": {
        if (this.lyricPresentation().mode === "plain" || this.lyricPresentation().mode === "unavailable") break;
        const pos = parseFloat(data.start ?? "0") || 0;
        if (this.state.livePlayback.hasSession) {
          if (this.state.livePlayback.snapshot?.canSeek) { this.playbackClock.markDiscontinuity(); await api.playerSeek(pos); }
        } else {
          this.state.samplePreviewPosition = pos;
          this.previewClock.set({ playing: this.state.samplePreviewPlaying, positionSecs: pos });
          await api.updatePreviewState({
            playing: this.state.samplePreviewPlaying,
            positionSecs: pos,
          });
          this.render();
        }
        break;
      }
      case "open-diagnostics":
        this.state.activeModal = "diagnostics";
        this.state.diagnostics = null;
        this.render();
        try {
          this.state.diagnostics = await api.getDiagnostics();
        } catch (err) {
          this.state.statusMessage = `Diagnostics failed: ${privateErrorText(err)}`;
        }
        this.render();
        break;
      case "refresh-diagnostics":
        this.state.diagnostics = await api.getDiagnostics();
        this.render();
        break;
      case "clear-diagnostics":
        await api.clearDiagnosticsLog();
        this.state.diagnostics = await api.getDiagnostics();
        this.render();
        break;
      case "open-settings":
        try {
          this.state.windows = await api.toggleSettingsWindow();
          this.render();
        } catch (err) {
          this.state.statusMessage = `Settings window error: ${privateErrorText(err)}`;
          this.render();
        }
        break;
      case "open-folder":
        this.openLyricsFolder();
        break;
      case "folder-save":
        await this.saveLyricsFolder();
        break;
      case "import-lyrics":
        this.chooseLyricsFile();
        break;
      case "open-editor":
        this.openLyricsEditor();
        break;
      case "editor-insert-time":
        this.insertEditorTimestamp();
        break;
      case "editor-save":
        await this.saveLyricsEditor();
        break;
      case "close-modal":
        if (this.state.activeModal === "editor" && this.editorDraft?.saving) break;
        if (this.state.activeModal === "folder" && this.folderDraft?.saving) break;
        this.editorDraft = null;
        this.folderDraft = null;
        this.state.activeModal = null;
        this.render();
        break;
    }
  }
}
