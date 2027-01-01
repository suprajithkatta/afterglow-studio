# Changelog

Historical upstream changes to the original Afterglow project by RajaKarthik89 are retained here for attribution and context. These entries describe the original native macOS implementation, which is not included in this Windows-only source snapshot; they are not release claims for the Windows port. See the [README](README.md) for this snapshot's actual scope.

## [1.0.0] - 2026-12-28

### Added
- **Kinetic Pro (`KineticTypographyEngine`)** with 20 distinct kinetic typography presets, progressive word-by-word reveals (exact word timestamps when available, honest line-duration interpolation otherwise), blur-to-focus transitions, active-word glow and exact-width animated underlines, confident-section chorus expansion, audio-reactive signals, and a live-preview **Typography** Preferences tab.
- **Notification Flow (`NotificationLyricsEngine`)** presenting synchronized lyrics as stacked dark smoked Liquid Glass notification cards (3 or 5 cards) with `Ambient Violet`, `Artwork Glow`, and `Original Artwork` backgrounds, continuous depth-based transitions, specular rim highlights, and a live-preview **Notification** Preferences tab.
- **Motion Engine 2.0** rebuilding all 30 Motion Graphics Systems (`MotionGraphicsSystems.swift`) and 22 Animation Presets (`PresetLibrary.swift`), introducing `MotionPrimitives.swift` (easing curves, 10 surface materials, 7 camera modes, phase timeline, cluster-safe splitter, 8 particle behaviors), expanding `MetalShaderStage.swift` to 10 runtime-compiled MSL shaders, upgrading Auto Director 2.0 with phrase semantics and anti-repetition variation, and redesigning the Playground library UI.
- **Full Album Artwork Background** (`FullArtworkBackgroundLayer`) with persistent local storage under `~/Library/Application Support/Afterglow/`, `Aspect Fill` fullscreen coverage, `Original Image` / `Color Theme` display modes, `Static` / `Subtle Movement` modes, `Center` / `Top` / `Bottom` positioning, blur/darkness/opacity sliders, and transparent compositing beneath Motion 30 and other engines.
- **Apple Music & Multilingual Telugu Lyrics Engine** (`MultilingualLyrics.swift`, `LyricsDiagnosticsView.swift`, `UnsyncedLyricsView.swift`, `AppleMusicCompanion.swift`): Telugu script and Romanized Telugu detection, Unicode NFC preservation, transliteration/compound query expansion, confidence scoring with dub/wrong-song rejection, full unsynchronized lyrics rendering, Core Text fallback fonts, and a live Lyrics Diagnostics panel + `--diagnose-track` CLI mode.
- **Universal Audio & Music Identification** (`UniversalAudioEngine.swift`, `MusicIdentificationEngine.swift`): local Accelerate vDSP FFT spectrum analysis, Core Audio process discovery, and optional browser/ShazamKit fallback hooks.
- **Production Hardening**: macOS Keychain storage (`KeychainStore.swift`) for optional BYO API credentials (`Musixmatch`, `Cider`), automatic migration out of plaintext `UserDefaults`, `CFBundleDisplayName` in `AppInfo.plist`, expanded `.gitignore`, `LICENSE`, `CONTRIBUTING.md`, and clean shutdown via `applicationWillTerminate`.

### Performance
- Eliminated the `19.14 ms/call` uncached `CTFontManagerCopyAvailableFontFamilyNames()` bottleneck in `TeluguTypography` by caching installed Telugu families, best Telugu font name, SwiftUI `Font`, `NSFont` (bucketed by script across Telugu, Devanagari, Tamil, Kannada, Malayalam, other Indic, Arabic, Thai, and Latin), PostScript fallbacks, and `measuredWordWidth` (`5,000` warm multilingual lookups in `~2.75 ms`).
- Cached `NSRegularExpression` instances in `LRCParser`, `LyricsFormats`, and `MusicStructureAnalyzer` and removed all `try!` force-unwraps across `Sources/Afterglow/`.
- Debounced continuous preference persistence (`schedulePersist`, 180 ms coalesced `Task`) with flush-on-terminate.
- Paused `FlowLyricsView`'s `TimelineView` when playback is paused, hoisted `activeIndex` outside `LyricsTimeline`'s `ForEach`, hoisted `isComplex` outside `MotionTypography.fitFontSize`'s loop, and skipped `.blur(radius:)` when `blur <= 0.25`.

### Fixed
- Fixed macOS SwiftUI hit-testing overflow where `.aspectRatio(contentMode: .fill)` / `.scaledToFill()` on background layers could swallow clicks on `engineStrip`, `galleryStrip`, and Settings controls.
- Fixed sidebar style selection to switch `selectedEngine` back to `.kinetic` and clear `flowLyricsEnabled`.
- Fixed Telugu mid-word wrapping in `Letter Cascade` and AppKit-backed scrolling snapshot rendering for `UnsyncedLyricsView`.
- Fixed `Notification Flow` card readability by replacing milky `.ultraThinMaterial` compositing with dark smoked violet Liquid Glass and fixing `Kinetic Pro` active-word underline width.
