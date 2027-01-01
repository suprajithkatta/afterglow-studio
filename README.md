# Afterglow Studio

Windows • v0.2.0

A desktop lyrics studio and real-time music visualizer. Afterglow brings the currently playing track, synchronized lyrics, album artwork and animated typography together in an immersive listening experience.

**Windows port and ongoing development: Suprajith Katta (`suprajithkatta`).** This is a Windows-first desktop application built with Rust, Tauri, TypeScript and WebView2, expanding the original Afterglow concept into a dedicated Windows listening studio. The original native macOS version is not included in this repository and has not been revalidated here.

## Platform status

Windows 10 22H2 x64 and Windows 11 x64 are the intended targets for this source snapshot; older Windows builds and other CPU architectures have not been validated. It is under active development. The reviewed v0.2.0 Windows installer is available under GitHub Releases. macOS, Linux and other targets are not included or supported here. Actual animation performance depends on the display, system workload, artwork, WebView2, graphics driver and visual style. A high-refresh display is not a guarantee of a particular FPS.

## Windows development

Suprajith Katta develops and maintains the Windows port, including its native Rust/Tauri application host, Windows media-session and credential integration, redesigned Listening Room and Cinema experiences, artwork-adaptive palettes, playback and navigation controls, distinct fullscreen paths with an auto-hiding HUD, input-safe overlay and floating windows, and expanded lyric motion and typography. The Windows work also adds native and browser regression suites, rendering/performance improvements, provider and local-input limits, privacy hardening, Windows packaging, and the signed updater.

**Collaborator and original macOS developer:** RajaKarthik89 (`RajaKarthik89/afterglow`). The original MIT copyright and license are retained.

## What Afterglow does

- **Listening Room and Cinema** — Editorial artwork-and-lyrics view, an immersive in-app visualizer, native fullscreen on Windows, a compact playback dock and on-demand style/controls panels. Fullscreen from the Listening Room expands the same Studio window; switching between the Listening Room and Cinema tabs while fullscreen retains that window. From windowed Cinema, Fullscreen instead opens the separate native Cinema visualizer. Fullscreen/Exit or Escape restores the appropriate windowed view. In same-window Studio fullscreen, controls fade after inactivity and return on pointer or keyboard activity; windowed controls stay visible. The Windows port also includes a floating lyric window, desktop overlay and system-tray controls.
- **Signed updater (eligible installed builds only)** — Preferences supports a manual check, opt-in periodic checks and explicit download/installation. The native Windows confirmation is required before installation; an update is not silently installed. It is disabled for ordinary keyless source/CI builds, portable copies, offline mode and isolated QA.
- **Live playback** — Windows reads compatible media sessions through the system media transport API. Playback actions depend on the active application's reported capabilities. Unsupported controls are disabled.
- **Live artwork and appearance** — Artwork-derived palette matching, independent visualizer color matching, named app themes and artwork position, movement, blur, darkness and opacity settings. A missing artwork or disabled match uses the selected theme and renderer defaults.
- **Lyrics and typography** — 19 classic Kinetic styles, Flow, Cinema, Float, Pulse and Minimal engines, 30 motion systems, 22 motion presets, 20 Kinetic Pro presets and Notification Flow. Word-timed and line-timed lyrics follow supplied timestamps; plain lyrics are clearly marked unsynchronized. The idle sample uses original fixture text.
- **Lyrics sources** — Import or discover local text and timestamped lyric files, adjacent sidecars and supported embedded lyrics; optional online providers include LRCLIB, Lyrics.ovh, MusicBrainz metadata enrichment, and user-configured Musixmatch and Cider credentials. Available results and precision depend on the source.
- **Multilingual rendering** — Unicode-preserving parsing and matching, including Telugu and Romanized Telugu support, plus a local lyrics editor and diagnostic controls. Not every provider supplies word-level timing.
- **Optional audio-reactive visuals** — Local spectrum analysis via WASAPI on Windows. GPU-backed shader effects are optional; CPU visual paths remain available.

Visual direction takes inspiration from contemporary lyric presentation, including Verci. Afterglow's renderers and included app icon are independent procedural implementations; Afterglow is not affiliated with Verci, Apple, Spotify or the lyrics providers.

## Windows: install or build

The Windows build is a Tauri desktop application with embedded frontend assets; **Rust, Node.js and a local web development server are not required to run the packaged application**.

### Requirements

- Windows 10 22H2 or Windows 11, x64 (64-bit). Older Windows versions are untested.
- Current, patched Microsoft Edge WebView2 Evergreen Runtime (a separately licensed Microsoft prerequisite; the local NSIS installer can download Microsoft's bootstrapper if it is missing, rather than bundling a fixed browser runtime).
- For live playback, a desktop music player that exposes a compatible Windows media session.
- Hardware-accelerated graphics with WebGL2 are optional for richer effects. CPU rendering paths remain available; 120/240 Hz displays do not guarantee that animation frame rate.
- **Preliminary hardware guidance (not validated minimums):** a dual-core CPU and 4 GB RAM are a suggested starting point for basic use; a four-core CPU and 8 GB RAM are suggested for heavier effects and multitasking. Actual performance depends on the device and selected style.
- **Storage:** an earlier Windows review executable measured approximately 17 MB. This is an observation, not a minimum free-space requirement; WebView2, installation files, local caches and user data require additional space.
- For building: Node.js 22, Python 3.11 or newer (standard library only), Rust 1.101.0 (the reviewed toolchain) with the `x86_64-pc-windows-msvc` target, and the Microsoft C++ Build Tools / Windows SDK required by Tauri.

### Release installation and source-only CI

**[Download Afterglow Studio v0.2.0 installer (Windows x64)](https://github.com/suprajithkatta/afterglow-studio/releases/download/v0.2.0/Afterglow_0.2.0_x64-setup.exe)**

- [Portable ZIP](https://github.com/suprajithkatta/afterglow-studio/releases/download/v0.2.0/Afterglow-0.2.0-windows-x64-portable.zip) — runs without installing; automatic updater is disabled.
- [Release notes and all assets](https://github.com/suprajithkatta/afterglow-studio/releases/tag/v0.2.0)
- [SHA-256 checksums](https://github.com/suprajithkatta/afterglow-studio/releases/download/v0.2.0/SHA256SUMS.txt), [MIT license](https://github.com/suprajithkatta/afterglow-studio/releases/download/v0.2.0/LICENSE.txt), [third-party notices](https://github.com/suprajithkatta/afterglow-studio/releases/download/v0.2.0/THIRD_PARTY_NOTICES.txt)

Verify the downloaded installer or portable ZIP against the published SHA-256 checksum before running it.

The installer is cryptographically signed for Afterglow's updater, **not Authenticode code-signed**. Windows may identify it as an unknown publisher or show a SmartScreen warning. Only install software obtained from the official release and verified against its published checksum.

The public repository contains Windows source. Release assets are reviewed and published separately from source CI. The Windows source-check workflow compiles and tests the application on a hosted runner, including native fullscreen/HUD and input-safety checks when an interactive display is available, and synthetic updater Preferences regressions. It does not build an installer or publish downloadable binaries, archives or diagnostic-report artifacts. Local packaging commands are included for development and reproducibility. There is no automatic binary release or download in the public workflow; future packaged distributions require separate release review.

If you build locally, the executable is unsigned and Windows may warn about it. Verify any accompanying SHA-256 checksums and only run software built from a source you trust.

### Build from source

From the repository root in PowerShell:

```powershell
rustup toolchain install 1.101.0 --component rustfmt --target x86_64-pc-windows-msvc
rustup override set 1.101.0

Push-Location apps/desktop-ui
npm ci
npm run build
npm run test:parity
Pop-Location

cargo fmt --check
cargo test -p afterglow-core --target x86_64-pc-windows-msvc
cargo test -p afterglow-platform-win --target x86_64-pc-windows-msvc

# Tauri bundles the project license and generated notices. Generate them
# before building or testing the desktop crate.
cargo fetch --locked --target x86_64-pc-windows-msvc
python Scripts/generate-third-party-notices.py --target x86_64-pc-windows-msvc --output dist-release/THIRD_PARTY_NOTICES.txt

Push-Location crates/afterglow-desktop
npx --yes @tauri-apps/cli@2.13.1 build --target x86_64-pc-windows-msvc --bundles nsis
Pop-Location

cargo test -p afterglow-desktop --release --target x86_64-pc-windows-msvc
```

The review executable is in `target/x86_64-pc-windows-msvc/release/`; the NSIS installer is under the corresponding `bundle/nsis/` directory. The generated local third-party notices are in `dist-release/`. Public CI does not stage or upload downloadable files.

The notice generator inventories locked dependencies, NSIS and installer plugins, the Microsoft WebView2 SDK loader, and the tested Rust toolchain notices. The strict notice inventory was verified with no unresolved notice sources for the exact audited v0.2.0 Windows release build and toolchain (Rust 1.101.0). This is a conservative text inventory, not a legal compliance guarantee or an authorization to distribute binaries. The included `Scripts/notices/` files are legal text assets, not compiled software. For any future binary distribution, rerun the generator with `--strict`, review the results and include the unchanged project MIT license and complete generated notices; dependency, installer-tool or toolchain changes require renewed checks and any matching legal-source updates. `--skip-installer-downloads` is for private review/source checks and deliberately marks notices incomplete. Public CI does not execute a binary release workflow.

For additional browser integration, renderer, layout and frame-work benchmarks, see [the frontend test guide](apps/desktop-ui/tests/README.md). Headless browser timings do not demonstrate physical 120/240 Hz display smoothness; native interactive input and display tests need a suitable Windows session.

## How signed updates work

The default source checkout and public CI are keyless, so the built application cannot contact the update endpoint. The owner-controlled release process can intentionally compile a reviewed build with the tracked updater **public key** as its trust anchor. Only the public key is committed; the owner retains the encrypted private signing key and passphrase separately. CI does not sign or publish installers. Updater signatures authenticate update artifacts; they are not Windows Authenticode code signatures.

The initial v0.2.0 updater-signed installer must be downloaded and installed manually from the official release. Eligible installed copies use the designated [public update manifest](https://github.com/suprajithkatta/afterglow-studio/releases/latest/download/latest.json) to check for a newer version. Downloads are bounded and the updater verifies the release artifact against the compiled trust anchor; native confirmation is required before installation. The v0.2.0 release assets and updater signature were verified; a real public upgrade to a later version has not yet been tested.

The public copy of the release-preparation helper explicitly disables private tagged CI candidate construction. It validates aligned versions and keyless public CI offline; its manifest command can verify an owner-signed installer and generate a local manifest, but never signs or uploads. Any future signed release is a separate reviewed action, including strict third-party notices and a fresh dependency/security check.

## Repository structure

| Path | Purpose |
| --- | --- |
| `apps/desktop-ui/` | Windows frontend, UI, canvas/WebGL renderers, worker shaders and browser tests |
| `crates/afterglow-core/` | Rust lyric parsing, matching, providers, cache and playback-clock primitives |
| `crates/afterglow-platform-win/` | Windows media session integration, credential storage, audio capture and power support |
| `crates/afterglow-desktop/` | Tauri host, native Windows windows, tray, settings and integration tests |
| `Tests/Fixtures/Lyrics/` | Synthetic shared lyric fixtures required by Rust tests |
| `Scripts/generate-third-party-notices.py`, `Scripts/notices/` | Local third-party notice generator and reviewed legal-text inputs |
| `Scripts/prepare-updater-release.py`, `Scripts/test-prepare-updater-release.py`, `Scripts/keys/` | Offline release-preparation policy and updater public trust anchor |
| `.github/workflows/windows-release.yml` | Windows source-compilation and regression workflow (no artifact publishing) |

## Privacy and local storage

- **Updater:** eligible installed builds may check the fixed public release endpoint manually or if periodic checks are explicitly enabled. Keyless, portable, offline and QA builds cannot perform updater network operations. Update installation requires confirmation.
- **Online lookup is optional:** when enabled, the lyrics pipeline sends relevant current-track search metadata (such as title, artist, album, duration and available ISRC) to enabled lyrics/metadata services. Each provider's own privacy terms apply. Offline mode bypasses app-managed online provider lookup and uses available local material/cache.
- **Network folders:** if you choose a UNC path or another network-backed lyrics folder, Windows may contact that file server and initiate network authentication using your Windows network settings. Offline mode does not prevent Windows filesystem access to folders you explicitly select; use trusted local folders if you want to avoid network access.
- **Input limits:** provider responses and local lyric/sidecar reads are subject to bounded read limits to reduce excessive memory and parsing work. Oversized or invalid inputs may be rejected rather than loaded fully.
- **Local data:** settings, lyric caches, timestamps, imported or manually edited lyrics and related track metadata may remain on the device. Cache expiry is applied by the app; it is not an encrypted archive. Windows uses the user's `%LOCALAPPDATA%\Afterglow\` directory.
- **Provider credentials:** optional BYO Musixmatch and Cider credentials use Windows Credential Manager. The Windows Cider integration sends its token only to the configured local loopback service. Never place provider keys in source, settings screenshots or issue reports.
- **Audio/media permissions:** live track metadata and optional local audio analysis are used for app features. An online lyric search is not an audio-stream upload; local audio visualization uses spectrum data.
- **Share carefully:** album art, track names, lyric text, local paths and diagnostic logs may reveal listening activity or personal data. Review and redact them before posting screenshots, reports or build logs. See [SECURITY.md](SECURITY.md).

Uninstalling or deleting the portable folder may leave per-user settings, cache and credential entries. Remove those explicitly if you want to clear local data.

## Screenshots and source samples

The repository does not include screenshots of users' listening sessions, music recordings or a bundled commercial lyric library. Test lyric files and preview fixtures are synthetic examples. Generate your own local previews with synthetic artwork and lyrics when sharing the project publicly.

Browser renderer previews and native Windows tests are described in [the frontend test guide](apps/desktop-ui/tests/README.md).

## License and attribution

The original project's copyright notice and [MIT license](LICENSE) are retained unchanged. The Windows port and its subsequent improvements by Suprajith Katta are provided under the same MIT license. Third-party dependencies remain subject to their respective licenses. The project license does not grant rights to album artwork, recordings or lyric text supplied by a player, an online provider or a local file. Before publicly redistributing a packaged build, repeat the strict third-party notice audit for that exact build, include the unchanged project license and required third-party notices, and verify the applicable distribution requirements.

See [CHANGELOG.md](CHANGELOG.md) for historical upstream development context and [CONTRIBUTING.md](CONTRIBUTING.md) for Windows-only development instructions.
