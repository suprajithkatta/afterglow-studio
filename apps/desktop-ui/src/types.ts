export interface KineticTypographySettings {
  activePreset: string;
  fontFamily: string;
  fontSizeScale: number;
  fontWeight: string;
  letterSpacing: number;
  wordSpacing: number;
  animationSpeed: number;
  blurIntensity: number;
  glowIntensity: number;
  animationDuration: number;
  backgroundOpacity: number;
  wordHighlightEnabled: boolean;
  audioReactivity: number;
}

export interface NotificationFlowSettings {
  cardWidthScale: number;
  cardHeightScale: number;
  cornerRadius: number;
  cardSpacing: number;
  visibleCards: number;
  glassTransparency: number;
  backgroundBlur: number;
  borderIntensity: number;
  glowIntensity: number;
  animationSpeed: number;
  typographyScale: number;
  fontFamily: string;
  backgroundStyle: string;
  audioReactivity: number;
}

export interface PersistedState {
  selectedStyle: string;
  selectedEngine?: string;
  activeExperience?: string;
  kineticTypography?: KineticTypographySettings;
  notificationFlow?: NotificationFlowSettings;
  appTheme?: string;
  selectedMotionSystem?: string;
  autoMotionDirector?: boolean;
  semanticMotionEnabled?: boolean;
  artDirectionProfile?: string;
  compositionMode?: string;
  activeSequenceName?: string;
  motionSpeed?: number;
  motionDepth?: number;
  motionParticleDensity?: number;
  motionComplexity?: number;
  motionMaterial?: string;
  motionCameraMode?: string;
  selectedPreset?: string;
  autoDirectorEnabled?: boolean;
  presetDuration?: number;
  presetIntensity?: number;
  filmGrainEnabled?: boolean;
  ambientParticlesEnabled?: boolean;
  selectedPlayer: string;
  fontName: string;
  textScale: number;
  textColor: string;
  accentColor: string;
  secondaryColor: string;
  matchArtwork: boolean;
  backgroundSourceMode?: string;
  backgroundMotionMode?: string;
  backgroundPosition?: string;
  backgroundBlur?: number;
  backgroundDarkness?: number;
  backgroundOpacity?: number;
  customBackgroundImagePath?: string;
  overlayEnabled: boolean;
  overlayAlwaysOnTop?: boolean;
  overlayOpacity?: number;
  overlayPlacement?: string;
  flowLyricsEnabled?: boolean;
  cinemaAnimationSpeed?: number;
  cinemaBackgroundBlur?: boolean;
  lrclibEnabled?: boolean;
  lyricsOvhEnabled?: boolean;
  offlineOnlyMode?: boolean;
  isrcEnrichmentEnabled?: boolean;
  autoBluetoothDelay?: boolean;
  trackNotificationsEnabled?: boolean;
  keepAwake: boolean;
  displayIDs: string[];
  pinnedStyles: string[];
  perTrackOffsets: Record<string, number>;
  selectedIdentity?: string;
  lyricFolderPath?: string;
}

export interface StyleDescriptor {
  id: string;
  group: string;
  note: string;
}

export interface PresetDescriptor {
  id: string;
  category: string;
}

export interface MotionSystemDescriptor {
  id: string;
  category: string;
  usesGpuShader: boolean;
}

export interface ThemeDescriptor {
  id: string;
  isDark: boolean;
}

export interface Catalog {
  styleGroups: string[];
  styles: StyleDescriptor[];
  engines: string[];
  experiences: string[];
  presets: PresetDescriptor[];
  motionSystems: MotionSystemDescriptor[];
  kineticPresets: string[];
  kineticWeights: string[];
  themes: ThemeDescriptor[];
  players: string[];
  overlayPlacements: string[];
  compositionModes: string[];
  artDirectionProfiles: string[];
  motionMaterials: string[];
  motionCameraModes: string[];
  notificationBackgrounds: string[];
  backgroundSources: string[];
  backgroundMotions: string[];
  backgroundPositions: string[];
}

export interface LyricWord {
  text: string;
  start: number;
  end: number;
}

export interface LyricLine {
  start: number;
  text: string;
  words: LyricWord[];
}

export interface LyricDocument {
  id?: string;
  title: string;
  artist: string;
  sourceName: string;
  lines: LyricLine[];
  timing: "word" | "line" | "plain";
}

export interface PlaybackClockSnapshot {
  positionSecs: number;
  durationSecs: number;
  isPlaying: boolean;
  activeIdentity: string | null;
  source: string;
}

export interface AudioFrame {
  rms: number;
  peak: number;
  bass: number;
  mid: number;
  high: number;
  spectralFlux: number;
  transient: number;
  beatIntensity: number;
  vocalPresence: number;
  isSilent: boolean;
  isLiveSignal: boolean;
  spectrum: number[];
}

export interface RuntimeStreamPacket {
  event: string;
  uptimeSecs: number;
  playback: PlaybackClockSnapshot;
  audio: AudioFrame;
}

export interface DisplayInfo {
  id: string;
  name: string;
  isPrimary: boolean;
  physicalX: number;
  physicalY: number;
  physicalWidth: number;
  physicalHeight: number;
  scaleFactor: number;
  logicalWidth: number;
  logicalHeight: number;
}

export interface PlatformCapabilities {
  os: string;
  displayEnumeration: boolean;
  overlayWindowStyles: boolean;
  gsmtcMonitoring: boolean;
  wasapiCapture: boolean;
  credentialManager: boolean;
  keepAwake: boolean;
  toastNotifications: boolean;
  systemTray: boolean;
}

export interface LogEntry {
  timestampMs: number;
  level: string;
  target: string;
  message: string;
}

export interface DiagnosticsReport {
  appVersion: string;
  uptimeSecs: number;
  dataDir: string;
  settingsPath: string;
  settingsLoadedFromDisk: boolean;
  settingsLoadError: string | null;
  cachePath: string;
  cacheEntries: number;
  cacheIsrcMappings: number;
  providersReady: boolean;
  providerError: string | null;
  providerIds: string[];
  capabilities: PlatformCapabilities;
  displays: DisplayInfo[];
  logs: LogEntry[];
}

export interface PreviewPlaybackState {
  playing: boolean;
  positionSecs: number;
}

export interface OverlayWindowVerification {
  label: string;
  displayId: string;
  exStyleHex: string;
  hasLayered: boolean;
  hasTransparentClickThrough: boolean;
  hasTopmost: boolean;
  hasNoactivate: boolean;
  hasToolwindow: boolean;
  appwindowCleared: boolean;
  physicalX: number;
  physicalY: number;
  physicalWidth: number;
  physicalHeight: number;
  scaleFactor: number;
  windowDpi?: number;
  overlayHwnd?: string;
  windowFromPointHwnd?: string;
  clickThroughPassed?: boolean;
}

export interface CredentialStatus {
  musixmatchConfigured: boolean;
  ciderConfigured: boolean;
}

export interface TrayMenuItem {
  id: string;
  label: string;
  enabled: boolean;
  checked: boolean;
}

export interface WindowState {
  settingsOpen: boolean;
  floatingOpen: boolean;
  cinemaOpen: boolean;
  studioFullscreen?: boolean;
  overlayEnabled: boolean;
  overlayCount: number;
  overlayLabels: string[];
  overlayDisplayIds: string[];
  lastOverlayStoleFocus: boolean;
}

export interface GsmtcSessionSummary {
  sourceAppId: string;
  playerKind: "spotify" | "appleMusic" | "other";
  playbackStatus: string;
  isPlaying: boolean;
}

export interface GsmtcPlaybackSnapshot {
  sourceAppId: string;
  playerKind: "spotify" | "appleMusic" | "other";
  playerLabel: string;
  title: string;
  artist: string;
  album: string;
  albumArtist: string;
  trackNumber: number;
  genres: string[];
  playbackStatus: string;
  isPlaying: boolean;
  playbackRate: number | null;
  positionSecs: number;
  durationSecs: number;
  timelineLastUpdatedUnixSecs: number | null;
  timelineStale: boolean;
  canPlay: boolean;
  canPause: boolean;
  canSeek: boolean;
  canNext: boolean;
  canPrevious: boolean;
  artworkDataUrl: string | null;
  sessionIdentity: string;
}

export interface LivePlaybackState {
  seq: number;
  /** Version of the most recent full playback/track metadata event. */
  metadataSeq?: number;
  monitoringEnabled: boolean;
  hasSession: boolean;
  snapshot: GsmtcPlaybackSnapshot | null;
  availableSessions: GsmtcSessionSummary[];
  positionSecs: number;
  durationSecs: number;
  isPlaying: boolean;
  activeIdentity: string | null;
  offsetSecs: number;
  error: string | null;
}

/** Compact native clock packet; metadata/artwork stays in the last full state. */
export interface LivePlaybackTick {
  seq: number;
  metadataSeq: number;
  positionSecs: number;
  durationSecs: number;
}

export interface ProviderQueryAttempt {
  id: string;
  providerID: string;
  providerName: string;
  queryKind: string;
  queryString: string;
  httpStatus?: number;
  resultCount: number;
  matchedTitle?: string;
  matchedArtist?: string;
  confidence?: number;
  outcome: string;
  latencyMs: number;
}

export interface UniversalLyricsDiagnostics {
  attemptedProviders: string[];
  winningProvider?: string;
  resolvedISRC?: string;
  isrcSource: string;
  fromCache: boolean;
  cacheStatus: string;
  confidence?: number;
  confidenceSummary?: string;
  attempts: ProviderQueryAttempt[];
  failureReason?: string;
  notes: string[];
}

export interface LiveLyricsState {
  status: "idle" | "loading" | "found" | "instrumental" | "not_found" | "error";
  trackIdentity: string | null;
  document: LyricDocument | null;
  instrumental: boolean;
  diagnostics: UniversalLyricsDiagnostics | null;
  error: string | null;
}

export interface AudioDeviceInfo {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface AudioFormatInfo {
  sampleRateHz: number;
  channels: number;
  bitsPerSample: number;
  sampleFormat: string;
}

export interface AudioCaptureStatus {
  capturing: boolean;
  stateLabel: string;
  deviceId: string | null;
  deviceName: string | null;
  format: AudioFormatInfo | null;
  availableDevices: AudioDeviceInfo[];
  framesProcessed: number;
  framesPublished: number;
  publishedHz: number;
  error: string | null;
}

export interface AudioStreamPacket {
  frame: AudioFrame;
  framesProcessed: number;
  framesPublished: number;
  publishedHz: number;
  capturing: boolean;
}

export interface BootstrapState {
  settings: PersistedState;
  catalog: Catalog;
  sampleLyrics: LyricDocument;
  sampleLoopDurationSecs: number;
  preview: PreviewPlaybackState;
  playback: PlaybackClockSnapshot;
  livePlayback: LivePlaybackState;
  liveLyrics: LiveLyricsState;
  audioStatus: AudioCaptureStatus;
  audio: AudioFrame;
  displays: DisplayInfo[];
  capabilities: PlatformCapabilities;
  windows: WindowState;
  statusMessage: string;
}

/** Native-only updater snapshot; deliberately excludes URLs, signing material,
 * response bodies, local paths and installer arguments. */
export type UpdatePhase = "disabled" | "idle" | "checking" | "current" | "available" | "downloading" | "ready" | "installing" | "error";
export type UpdateDisabledReason = "qa" | "unsupported" | "unconfigured" | "portable" | "offline" | "invalidInstall";
export type UpdateErrorCategory = "network" | "manifest" | "version" | "signature" | "size" | "installation" | "busy" | "preference" | "confirmation";
export interface UpdateStatus {
  revision: number;
  phase: UpdatePhase;
  currentVersion: string;
  version: string | null;
  receivedBytes: number;
  totalBytes: number | null;
  periodicChecks: boolean;
  disabledReason?: UpdateDisabledReason | null;
  errorCategory?: UpdateErrorCategory | null;
}
