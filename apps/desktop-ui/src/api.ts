import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { privateErrorText } from "./ui/privacy";
import type {
  AudioCaptureStatus,
  AudioDeviceInfo,
  AudioFrame,
  AudioStreamPacket,
  BootstrapState,
  Catalog,
  CredentialStatus,
  DiagnosticsReport,
  DisplayInfo,
  LiveLyricsState,
  LivePlaybackState,
  LivePlaybackTick,
  LyricDocument,
  OverlayWindowVerification,
  PersistedState,
  PreviewPlaybackState,
  RuntimeStreamPacket,
  TrayMenuItem,
  UpdateStatus,
  WindowState,
} from "./types";


// The native smoke test injects this observer into real WebView pages. For
// ordinary users there is no observer and the normal Tauri invocation is used.
type FullscreenQaReporter = (stage: string, details: Record<string, unknown>) => void;

function invokeCinema(
  command: "toggle_cinema_window" | "close_cinema_window" | "set_studio_fullscreen",
  args?: { displayId: string | null } | { fullscreen: boolean },
): Promise<WindowState> {
  const observer = (globalThis as typeof globalThis & {
    __agNativeFullscreenQaTrace?: FullscreenQaReporter;
  }).__agNativeFullscreenQaTrace;
  const pending = invoke<WindowState>(command, args);
  if (typeof observer === "function") {
    const report = (stage: string, details: Record<string, unknown>) => {
      try { observer(stage, details); } catch { /* diagnostics must not affect controls */ }
    };
    report("frontend-ipc-start", { command });
    void pending.then(
      state => report("frontend-ipc-resolved", { command, cinemaOpen: state.cinemaOpen, studioFullscreen: state.studioFullscreen }),
      error => report("frontend-ipc-rejected", { command, error: privateErrorText(error, 500) }),
    );
  }
  return pending;
}

export const api = {
  getBootstrapState(): Promise<BootstrapState> {
    return invoke<BootstrapState>("get_bootstrap_state");
  },

  getSettings(): Promise<PersistedState> {
    return invoke<PersistedState>("get_settings");
  },

  saveSettings(incoming: PersistedState): Promise<PersistedState> {
    return invoke<PersistedState>("save_settings", { incoming });
  },

  resetSettings(): Promise<PersistedState> {
    return invoke<PersistedState>("reset_settings");
  },

  getWindowState(): Promise<WindowState> {
    return invoke<WindowState>("get_window_state");
  },

  toggleSettingsWindow(): Promise<WindowState> {
    return invoke<WindowState>("toggle_settings_window");
  },

  closeSettingsWindow(): Promise<WindowState> {
    return invoke<WindowState>("close_settings_window");
  },

  toggleFloatingWindow(): Promise<WindowState> {
    return invoke<WindowState>("toggle_floating_window");
  },

  closeFloatingWindow(): Promise<WindowState> {
    return invoke<WindowState>("close_floating_window");
  },

  setStudioFullscreen(fullscreen: boolean): Promise<WindowState> {
    return invokeCinema("set_studio_fullscreen", { fullscreen });
  },

  toggleCinemaWindow(displayId?: string): Promise<WindowState> {
    return invokeCinema("toggle_cinema_window", { displayId: displayId ?? null });
  },

  closeCinemaWindow(): Promise<WindowState> {
    return invokeCinema("close_cinema_window");
  },

  syncOverlayWindows(): Promise<WindowState> {
    return invoke<WindowState>("sync_overlay_windows");
  },

  getOverlayVerification(): Promise<OverlayWindowVerification[]> {
    return invoke<OverlayWindowVerification[]>("get_overlay_verification");
  },

  updatePreviewState(preview: PreviewPlaybackState): Promise<PreviewPlaybackState> {
    return invoke<PreviewPlaybackState>("update_preview_state", { preview });
  },

  cycleActiveVisual(delta: number): Promise<PersistedState> {
    return invoke<PersistedState>("cycle_active_visual", { delta });
  },

  getLivePlaybackState(): Promise<LivePlaybackState> {
    return invoke<LivePlaybackState>("get_live_playback_state");
  },

  getLiveLyricsState(): Promise<LiveLyricsState> {
    return invoke<LiveLyricsState>("get_live_lyrics_state");
  },

  validateLyricFolder(path: string): Promise<string> {
    return invoke<string>("validate_lyric_folder", { path });
  },

  saveEditedLyrics(trackIdentity: string, title: string, artist: string, text: string): Promise<LiveLyricsState> {
    return invoke<LiveLyricsState>("save_edited_lyrics", { trackIdentity, title, artist, text });
  },

  togglePlayerMonitoring(): Promise<boolean> {
    return invoke<boolean>("toggle_player_monitoring");
  },

  refreshPlayer(): Promise<void> {
    return invoke<void>("refresh_player");
  },

  playerPlayPause(): Promise<void> {
    return invoke<void>("player_play_pause");
  },

  playerNext(): Promise<void> {
    return invoke<void>("player_next");
  },

  playerPrevious(): Promise<void> {
    return invoke<void>("player_previous");
  },

  playerSeek(positionSecs: number): Promise<void> {
    return invoke<void>("player_seek", { positionSecs });
  },

  retryLyricsLookup(bypassCache: boolean): Promise<void> {
    return invoke<void>("retry_lyrics_lookup", { bypassCache });
  },

  updateTrackOffset(offsetSecs: number): Promise<number> {
    return invoke<number>("update_track_offset", { offsetSecs });
  },

  getAudioStatus(): Promise<AudioCaptureStatus> {
    return invoke<AudioCaptureStatus>("get_audio_status");
  },

  getAudioDevices(): Promise<AudioDeviceInfo[]> {
    return invoke<AudioDeviceInfo[]>("get_audio_devices");
  },

  startAudioCapture(deviceId?: string | null): Promise<AudioCaptureStatus> {
    return invoke<AudioCaptureStatus>("start_audio_capture", { deviceId: deviceId ?? null });
  },

  stopAudioCapture(): Promise<AudioCaptureStatus> {
    return invoke<AudioCaptureStatus>("stop_audio_capture");
  },

  subscribeAudioStream(onFrame: (packet: AudioStreamPacket) => void): Promise<void> {
    const channel = new Channel<AudioStreamPacket>();
    channel.onmessage = onFrame;
    return invoke<void>("subscribe_audio_stream", { onFrame: channel });
  },

  getCatalog(): Promise<Catalog> {
    return invoke<Catalog>("get_catalog");
  },

  getSampleLyrics(): Promise<LyricDocument> {
    return invoke<LyricDocument>("get_sample_lyrics");
  },

  getDisplays(): Promise<DisplayInfo[]> {
    return invoke<DisplayInfo[]>("get_displays");
  },

  // Only the native coordinator knows the fixed signed release endpoint,
  // version policy, installation path and user confirmation. No updater
  // command accepts URLs, signing keys, versions or installer arguments.
  getUpdateStatus(): Promise<UpdateStatus> {
    return invoke<UpdateStatus>("get_update_status");
  },

  checkForUpdates(): Promise<UpdateStatus> {
    return invoke<UpdateStatus>("check_for_updates");
  },

  setPeriodicUpdateChecks(enabled: boolean): Promise<UpdateStatus> {
    return invoke<UpdateStatus>("set_periodic_update_checks", { enabled });
  },

  downloadAvailableUpdate(): Promise<UpdateStatus> {
    return invoke<UpdateStatus>("download_available_update");
  },

  installVerifiedUpdate(): Promise<UpdateStatus> {
    return invoke<UpdateStatus>("install_verified_update");
  },

  discardUpdate(): Promise<UpdateStatus> {
    return invoke<UpdateStatus>("discard_update");
  },

  onUpdateStatus(cb: (status: UpdateStatus) => void): Promise<UnlistenFn> {
    return listen<UpdateStatus>("afterglow://update-status", ev => cb(ev.payload));
  },

  getCredentialStatus(): Promise<CredentialStatus> {
    return invoke<CredentialStatus>("get_credential_status");
  },

  setProviderCredential(account: "musixmatch.apiKey" | "cider.appToken", value: string): Promise<CredentialStatus> {
    return invoke<CredentialStatus>("set_provider_credential", { account, value });
  },

  deleteProviderCredential(account: "musixmatch.apiKey" | "cider.appToken"): Promise<CredentialStatus> {
    return invoke<CredentialStatus>("delete_provider_credential", { account });
  },

  getTrayMenuSnapshot(): Promise<TrayMenuItem[]> {
    return invoke<TrayMenuItem[]>("get_tray_menu_snapshot");
  },

  getDiagnostics(): Promise<DiagnosticsReport> {
    return invoke<DiagnosticsReport>("get_diagnostics");
  },

  clearDiagnosticsLog(): Promise<void> {
    return invoke<void>("clear_diagnostics_log");
  },

  subscribeRuntimeStream(onPacket: (packet: RuntimeStreamPacket) => void): Promise<void> {
    const channel = new Channel<RuntimeStreamPacket>();
    channel.onmessage = onPacket;
    return invoke<void>("subscribe_runtime_stream", { onPacket: channel });
  },

  onSettingsChanged(cb: (settings: PersistedState) => void): Promise<UnlistenFn> {
    return listen<PersistedState>("afterglow://settings-changed", (ev) => cb(ev.payload));
  },

  onWindowsChanged(cb: (windows: WindowState) => void): Promise<UnlistenFn> {
    return listen<WindowState>("afterglow://windows-changed", (ev) => cb(ev.payload));
  },

  onCinemaCloseError(cb: (message: string) => void): Promise<UnlistenFn> {
    return listen<string>("afterglow://cinema-close-error", (ev) => cb(ev.payload));
  },

  onPreviewChanged(cb: (preview: PreviewPlaybackState) => void): Promise<UnlistenFn> {
    return listen<PreviewPlaybackState>("afterglow://preview-changed", (ev) => cb(ev.payload));
  },

  onPlaybackChanged(cb: (playback: LivePlaybackState) => void): Promise<UnlistenFn> {
    return listen<LivePlaybackState>("afterglow://playback-changed", (ev) => cb(ev.payload));
  },

  onPlaybackTick(cb: (tick: LivePlaybackTick) => void): Promise<UnlistenFn> {
    return listen<LivePlaybackTick>("afterglow://playback-tick", (ev) => cb(ev.payload));
  },

  async subscribePlaybackEvents(
    onFull: (playback: LivePlaybackState) => void,
    onTick: (tick: LivePlaybackTick) => void,
  ): Promise<void> {
    // Reconcile once after both listeners install: a track change could have
    // happened after the bootstrap state was captured but before subscription.
    // The consumer's seq guard discards any already superseded response.
    await Promise.all([api.onPlaybackChanged(onFull), api.onPlaybackTick(onTick)]);
    onFull(await api.getLivePlaybackState());
  },

  onLyricsChanged(cb: (lyrics: LiveLyricsState) => void): Promise<UnlistenFn> {
    return listen<LiveLyricsState>("afterglow://lyrics-changed", (ev) => cb(ev.payload));
  },

  onAudioChanged(cb: (frame: AudioFrame) => void): Promise<UnlistenFn> {
    return listen<AudioFrame>("afterglow://audio-changed", (ev) => cb(ev.payload));
  },

  onAudioStatus(cb: (status: AudioCaptureStatus) => void): Promise<UnlistenFn> {
    return listen<AudioCaptureStatus>("afterglow://audio-status", (ev) => cb(ev.payload));
  },

  onDisplayChanged(cb: (scaleFactor: number) => void): Promise<UnlistenFn> {
    return listen<number>("afterglow://display-changed", (ev) => cb(ev.payload));
  },
};
