# Contributing to Afterglow Studio

This source snapshot is Windows-only. The original native macOS project is credited in the README and is not included in this snapshot.

## Development setup

Follow the [Windows build requirements and commands](README.md#windows-build-from-source). Use Windows 10/11 x64, Node.js 22, Python 3.11+, Rust 1.101.0 with the MSVC target, Visual Studio C++ Build Tools / Windows SDK and WebView2.

## Workflow

1. Use a separate development branch and keep commits focused.
2. Run frontend build/type-check and `npm run test:parity`; run `cargo fmt --check` and the core, Windows platform and desktop tests described in the README. Generate the required local notices before building or testing the desktop crate.
3. For renderer, layout, playback or input changes, follow the [frontend test guide](apps/desktop-ui/tests/README.md). Interactive Windows tests should use isolated profiles; headless measurements are not proof of actual display FPS.
4. Keep tests deterministic and preserve honest lyric timing provenance. Never invent word timestamps for plain or line-timed lyrics. Use synthetic lyrics/artwork in fixtures and previews.
5. Never commit build outputs, downloaded dependencies, installer packages, screenshots of personal listening sessions, caches, logs, browser profiles, credentials, signing keys or `.env` files. Optional Windows provider credentials belong in the user's Windows Credential Manager.
6. Public CI is keyless and source-check only. Never commit or upload an updater private signing key or passphrase. Only the validated public trust anchor belongs in source. Do not publish installers or manifests from public CI; do not publish executables or installers until the strict dependency-notice audit has been completed and distribution reviewed. Security issues should follow [SECURITY.md](SECURITY.md).

Use clear, focused commits (for example `feat:`, `fix:`, `perf:`, or `docs:`). Preserve the original MIT copyright and attribution.
