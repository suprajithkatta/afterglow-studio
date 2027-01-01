use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::matcher::TrackIdentity;
use crate::models::{LyricDocument, LyricTiming};
use crate::parsers::{parse_lrc, parse_plain, parse_srt, parse_ttml, parse_vtt, ParseMetadata};

/// Exact supported extension priority order matching Swift `SidecarLyricsFinder` & `readLyricsFolder`.
pub const SUPPORTED_EXTENSIONS: &[&str] = &["lrc", "ttml", "srt", "vtt", "txt"];

const MAX_SCANNED_FILES: usize = 6_000;
const MAX_SINGLE_FILE_BYTES: u64 = 1_000_000;
const MAX_TOTAL_BYTES: u64 = 50_000_000;
const MAX_SCANNED_ENTRIES: usize = 24_000;
const MAX_SCANNED_DIRECTORIES: usize = 2_000;

#[derive(Clone, Copy)]
struct ScanLimits {
    files: usize,
    entries: usize,
    directories: usize,
}

fn is_reparse_or_symlink(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn open_lyrics_file(path: &Path) -> Option<fs::File> {
    let before = fs::symlink_metadata(path).ok()?;
    if !before.is_file() || is_reparse_or_symlink(&before) {
        return None;
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Open the reparse point itself rather than following a file replaced
        // by a junction/symlink between the metadata check and open.
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).ok()?;
    let after = file.metadata().ok()?;
    if !after.is_file() || is_reparse_or_symlink(&after) {
        return None;
    }
    Some(file)
}

/// Read at most limit + one sentinel byte from the stream. Charge bytes
/// actually consumed even if a growing, invalid or partial file is rejected.
fn read_bounded_utf8(reader: impl Read, limit: u64) -> (Option<String>, u64) {
    let mut bytes = Vec::new();
    let result = reader.take(limit.saturating_add(1)).read_to_end(&mut bytes);
    let consumed = bytes.len() as u64;
    if result.is_err() || consumed > limit {
        return (None, consumed);
    }
    (String::from_utf8(bytes).ok(), consumed)
}

/// Mirrors Swift `SidecarLyricsFinder.findSidecarURL(forAudioPath:)`.
/// Checks adjacent `<stem>.<ext>` in priority order: `lrc`, `ttml`, `srt`, `vtt`, `txt`.
pub fn find_sidecar_path(audio_path: &Path) -> Option<PathBuf> {
    let raw = audio_path.as_os_str().to_string_lossy();
    if raw.trim().is_empty() {
        return None;
    }
    let dir = audio_path.parent()?;
    let stem = audio_path.file_stem()?.to_string_lossy();
    if stem.is_empty() {
        return None;
    }
    for ext in SUPPORTED_EXTENSIONS {
        let candidate = dir.join(format!("{stem}.{ext}"));
        if fs::symlink_metadata(&candidate)
            .is_ok_and(|metadata| metadata.is_file() && !is_reparse_or_symlink(&metadata))
        {
            return Some(candidate);
        }
    }
    None
}

/// Mirrors Swift `SidecarLyricsFinder.loadDocument(forAudioPath:track:)`.
pub fn load_sidecar_document(audio_path: &Path, track: &TrackIdentity) -> Option<LyricDocument> {
    let path = find_sidecar_path(audio_path)?;
    let (raw, _) = read_bounded_utf8(open_lyrics_file(&path)?, MAX_SINGLE_FILE_BYTES);
    let raw = raw?;
    if raw.trim().is_empty() {
        return None;
    }
    let file_name = path.file_name()?.to_string_lossy();
    let source_name = format!("Sidecar · {file_name}");
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    let meta = ParseMetadata {
        title: &track.title,
        artist: &track.artist,
        source_name: &source_name,
        album: (!track.album.is_empty()).then_some(track.album.as_str()),
        duration: (track.duration > 0.0).then_some(track.duration),
        track_identifier: track.track_identifier.as_deref(),
        isrc: None,
    };

    let doc = match ext.as_str() {
        "lrc" => parse_lrc(&raw, &meta),
        "ttml" => parse_ttml(&raw, &meta),
        "srt" => parse_srt(&raw, &meta),
        "vtt" => parse_vtt(&raw, &meta),
        _ => parse_plain(&raw, &meta),
    };

    if doc.lines.is_empty() {
        None
    } else {
        Some(doc)
    }
}

/// Mirrors Swift `AppModel.readLyricsFolder(_:)` in `Models.swift`.
/// Recursively scans `folder` deterministically, skipping hidden (`.`-prefixed) entries and
/// symlinks/reparse points under the selected root, enforcing 6,000 files, 24,000 directory
/// entries, 2,000 directories, 1 MB per file and 50 MB total, preferring timed over plain
/// documents on identity collisions, and sorting by title ascending (tie-broken by source_name).
pub fn read_lyrics_folder(folder: &Path) -> Vec<LyricDocument> {
    read_lyrics_folder_with_limits(
        folder,
        ScanLimits {
            files: MAX_SCANNED_FILES,
            entries: MAX_SCANNED_ENTRIES,
            directories: MAX_SCANNED_DIRECTORIES,
        },
    )
}

fn read_lyrics_folder_with_limits(folder: &Path, limits: ScanLimits) -> Vec<LyricDocument> {
    // The explicitly selected root itself may be a normal UNC share or a
    // linked library. Never follow child reparse points during traversal.
    let Ok(root_meta) = fs::metadata(folder) else {
        return Vec::new();
    };
    if !root_meta.is_dir() {
        return Vec::new();
    }

    let mut found: HashMap<String, LyricDocument> = HashMap::new();
    let mut inspected: usize = 0;
    let mut visited_entries: usize = 0;
    let mut visited_directories: usize = 0;
    let mut total_bytes: u64 = 0;
    let mut stack = vec![folder.to_path_buf()];

    while let Some(dir) = stack.pop() {
        if visited_directories >= limits.directories || visited_entries >= limits.entries {
            break;
        }
        visited_directories += 1;
        // Recheck a queued child just before enumeration, since it could
        // have been replaced while waiting in the traversal stack.
        if dir.as_path() != folder
            && !fs::symlink_metadata(&dir)
                .is_ok_and(|metadata| metadata.is_dir() && !is_reparse_or_symlink(&metadata))
        {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children = Vec::new();
        for entry in entries.take(limits.entries.saturating_sub(visited_entries)) {
            visited_entries += 1;
            if let Ok(entry) = entry {
                children.push(entry.path());
            }
        }
        // Deterministic traversal order across platforms and filesystems.
        children.sort();

        for path in children {
            if inspected >= limits.files || total_bytes >= MAX_TOTAL_BYTES {
                break;
            }
            let Some(name) = path.file_name().map(|n| n.to_string_lossy()) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if is_reparse_or_symlink(&meta) {
                continue;
            }
            if meta.is_dir() {
                if visited_directories + stack.len() < limits.directories {
                    stack.push(path);
                }
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            inspected += 1;

            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if !SUPPORTED_EXTENSIONS.contains(&ext.as_str()) {
                continue;
            }
            let size = meta.len();
            if size == 0 || size > MAX_SINGLE_FILE_BYTES {
                continue;
            }
            let remaining = MAX_TOTAL_BYTES.saturating_sub(total_bytes);
            if remaining == 0 || size > remaining {
                break;
            }
            let Some(file) = open_lyrics_file(&path) else {
                continue;
            };
            let (raw, consumed) = read_bounded_utf8(file, MAX_SINGLE_FILE_BYTES.min(remaining));
            total_bytes = total_bytes.saturating_add(consumed);
            let Some(raw) = raw else {
                continue;
            };
            let base = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let (file_artist, file_title) = title_and_artist_from_basename(&base);
            let source_name = name.into_owned();
            let parse_meta = ParseMetadata::new(&file_title, &file_artist, &source_name);

            let doc = match ext.as_str() {
                "lrc" => {
                    let parsed = parse_lrc(&raw, &parse_meta);
                    if parsed.lines.is_empty() {
                        parse_plain(&raw, &parse_meta)
                    } else {
                        parsed
                    }
                }
                "ttml" => {
                    let parsed = parse_ttml(&raw, &parse_meta);
                    if parsed.lines.is_empty() {
                        parse_plain(&raw, &parse_meta)
                    } else {
                        parsed
                    }
                }
                "srt" => parse_srt(&raw, &parse_meta),
                "vtt" => parse_vtt(&raw, &parse_meta),
                _ => parse_plain(&raw, &parse_meta),
            };

            if doc.lines.is_empty() {
                continue;
            }
            let key = doc.identity();
            if let Some(current) = found.get(&key) {
                if current.timing != LyricTiming::Plain && doc.timing == LyricTiming::Plain {
                    continue;
                }
            }
            found.insert(key, doc);
        }

        if inspected >= limits.files
            || total_bytes >= MAX_TOTAL_BYTES
            || visited_entries >= limits.entries
        {
            break;
        }
    }

    let mut docs: Vec<LyricDocument> = found.into_values().collect();
    docs.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.source_name.cmp(&b.source_name))
    });
    docs
}

/// Mirrors Swift `AppModel.titleAndArtist(from:)`.
pub fn title_and_artist_from_basename(basename: &str) -> (String, String) {
    let parts: Vec<&str> = basename.split(" - ").collect();
    if parts.len() <= 1 {
        (String::new(), basename.to_string())
    } else {
        (
            parts[0].trim().to_string(),
            parts[1..].join(" - ").trim().to_string(),
        )
    }
}

#[cfg(test)]
mod safety_tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn actual_bytes_are_bounded_even_if_file_size_changes() {
        assert_eq!(
            read_bounded_utf8(Cursor::new(b"abc"), 3),
            (Some("abc".into()), 3)
        );
        assert_eq!(read_bounded_utf8(Cursor::new(b"abcdef"), 3), (None, 4));
        assert_eq!(read_bounded_utf8(Cursor::new([0xffu8, 0xfe]), 3), (None, 2));
    }

    #[test]
    fn directory_and_entry_budgets_limit_traversal() {
        let root =
            std::env::temp_dir().join(format!("afterglow-sidecar-budget-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        for index in 0..4 {
            let dir = root.join(format!("dir-{index}"));
            fs::create_dir(&dir).unwrap();
            fs::write(
                dir.join(format!("Fixture Artist - Track {index}.txt")),
                "Synthetic fixture line",
            )
            .unwrap();
        }
        fs::write(
            root.join("Fixture Artist - Root.txt"),
            "Synthetic fixture line",
        )
        .unwrap();
        let only_root = read_lyrics_folder_with_limits(
            &root,
            ScanLimits {
                files: 100,
                entries: 100,
                directories: 1,
            },
        );
        let bounded_entries = read_lyrics_folder_with_limits(
            &root,
            ScanLimits {
                files: 100,
                entries: 2,
                directories: 100,
            },
        );
        let all = read_lyrics_folder(&root);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(only_root.len(), 1);
        assert!(bounded_entries.len() <= 2);
        assert_eq!(all.len(), 5);
    }

    #[cfg(unix)]
    #[test]
    fn child_symlink_directories_and_files_are_not_followed() {
        use std::os::unix::fs::symlink;
        let parent =
            std::env::temp_dir().join(format!("afterglow-sidecar-link-{}", uuid::Uuid::new_v4()));
        let root = parent.join("root");
        let outside = parent.join("outside");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("Outside.txt"), "Synthetic private fixture").unwrap();
        symlink(&outside, root.join("link")).unwrap();
        symlink(outside.join("Outside.txt"), root.join("Link.txt")).unwrap();
        assert!(read_lyrics_folder(&root).is_empty());
        assert!(find_sidecar_path(&root.join("Link.mp3")).is_none());
        fs::remove_dir_all(&parent).unwrap();
    }
}
