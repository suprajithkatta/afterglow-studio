# Security and privacy reporting

Afterglow is a desktop application that can read the active music session, use local lyric files and optional audio visualization, and query enabled online lyric or metadata providers. The application should be evaluated using the supported Windows source and the current build, not an assumed security guarantee for earlier or unreviewed versions.

## Report a security issue privately

If private vulnerability reporting is enabled on the repository, use GitHub's private vulnerability reporting feature. Otherwise, reach out privately through the maintainer's GitHub profile or another agreed private channel. Do not publish a detailed vulnerability or exploit in a public issue before it can be reviewed.

Include the affected version or commit, platform, a short description and a minimal reproduction using synthetic tracks, lyrics and artwork when possible.

## Safe diagnostics

- Never attach provider API keys, tokens, passwords, private signing keys, credentials, environment dumps or browser profiles. The tracked updater public key is a trust anchor; never share the private signing key or its passphrase.
- Review and redact diagnostics and screenshots before sharing. Remove track/artist names, lyric text, personal folder paths, device or account identifiers and artwork that you do not want to disclose.
- Optional provider credentials are stored per user in Windows Credential Manager. Local lyric/cache files and manual edits may contain plain-text metadata or lyric content.
- Online lyrics and metadata lookup can send track search metadata to enabled providers. Use offline mode when you do not want remote provider lookup.
- Build artifacts are currently unsigned review builds unless explicitly described otherwise. Obtain them from a trusted workflow or source and verify accompanying checksums.

Thank you for reporting issues responsibly.
