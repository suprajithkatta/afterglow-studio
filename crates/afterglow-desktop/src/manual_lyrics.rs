//! Persistent, append-only user-authored lyrics. Never writes the provider cache.
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use afterglow_core::{
    models::LyricDocument,
    normalizer,
    parsers::{parse_lrc, parse_plain, ParseMetadata},
};
use afterglow_platform_win::GsmtcPlaybackSnapshot;
use serde::{Deserialize, Serialize};

const MAX_INPUT_BYTES: usize = 256 * 1024;
const MAX_REVISION_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ManualTrackKey {
    normalized_identity: String,
    album: String,
    duration_seconds: i64,
}

impl ManualTrackKey {
    fn new(title: &str, artist: &str, album: &str, duration: f64) -> Self {
        Self {
            normalized_identity: normalizer::identity_key(artist, title),
            album: normalizer::normalize(album),
            duration_seconds: duration.round() as i64,
        }
    }

    pub(crate) fn from_snapshot(snap: &GsmtcPlaybackSnapshot) -> Self {
        Self::new(&snap.title, &snap.artist, &snap.album, snap.duration_secs)
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct ManualRevision {
    key: ManualTrackKey,
    saved_at_ns: u64,
    raw_text: String,
    document: LyricDocument,
}

/// Do not treat a timestamp or metadata-only row as plain lyric content.
fn contains_lyric_text(row: &str) -> bool {
    let mut rest = row.trim();
    loop {
        let end_mark = match rest.chars().next() {
            Some('[') => ']',
            Some('<') => '>',
            _ => return !rest.is_empty(),
        };
        let Some(end) = rest.find(end_mark) else {
            return !rest.is_empty();
        };
        let interior = &rest[1..end];
        if !interior.contains(':') {
            return true;
        }
        rest = rest[end + 1..].trim_start();
    }
}

pub(crate) fn parse_edited(text: &str, meta: &ParseMetadata<'_>) -> Result<LyricDocument, String> {
    let text = text.trim();
    if text.is_empty() || !text.lines().any(contains_lyric_text) {
        return Err("Enter at least one lyric line.".into());
    }
    if text.len() > MAX_INPUT_BYTES {
        return Err("Lyrics are too large (maximum 256 KiB).".into());
    }
    // Bound the existing enhanced-LRC parser's line × word mark expansion.
    let mut work = 0usize;
    if text.lines().count() > 5000
        || text.lines().any(|line| {
            let line_marks = line.matches('[').count();
            let word_marks = line.matches('<').count();
            work = work.saturating_add(line_marks.max(1) * word_marks.max(1));
            line.len() > 8192 || line_marks > 128 || word_marks > 128 || work > 20000
        })
    {
        return Err("Lyrics contain too many lines or timestamp marks.".into());
    }
    let mut document = parse_lrc(text, meta);
    document.lines.retain(|line| !line.text.trim().is_empty());
    if document.lines.is_empty() {
        document = parse_plain(text, meta);
        document
            .lines
            .retain(|line| contains_lyric_text(&line.text));
        document.source_name = "Edited plain text".into();
    } else {
        document.source_name = "Edited LRC".into();
    }
    if document.lines.is_empty() {
        return Err("Enter at least one lyric line.".into());
    }
    if document.lines.len() > 5000
        || document
            .lines
            .iter()
            .map(|line| line.words.len())
            .sum::<usize>()
            > 20000
        || document.lines.iter().any(|line| {
            !line.start.is_finite()
                || line.start < 0.0
                || line.words.iter().any(|word| {
                    !word.start.is_finite()
                        || word.start < 0.0
                        || word
                            .end
                            .is_some_and(|end| !end.is_finite() || end < word.start)
                })
        })
    {
        return Err("Lyrics have invalid or excessive timestamp marks.".into());
    }
    Ok(document)
}

fn revision_dir(data_dir: &Path, key: &ManualTrackKey) -> std::path::PathBuf {
    // Fixed FNV-1a encoding, not DefaultHasher (which is intentionally not stable).
    // Full key is still compared on read, so a hash collision cannot apply a wrong song.
    let mut hash = 0xcbf29ce484222325u64;
    let duration = key.duration_seconds.to_le_bytes();
    for field in [
        key.normalized_identity.as_bytes(),
        key.album.as_bytes(),
        duration.as_slice(),
    ] {
        for byte in (field.len() as u64).to_le_bytes().iter().chain(field) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    data_dir.join("manual_lyrics").join(format!("{hash:016x}"))
}

/// A new UUID-named revision preserves earlier edits, including concurrent saves
/// from another review/app instance. Only complete atomic JSON records are read.
pub(crate) fn persist(
    data_dir: &Path,
    key: ManualTrackKey,
    raw_text: &str,
    document: &LyricDocument,
) -> Result<(), String> {
    let saved_at_ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos().min(u64::MAX as u128) as u64)
        .unwrap_or(0);
    let directory = revision_dir(data_dir, &key);
    let revision = ManualRevision {
        key,
        saved_at_ns,
        raw_text: raw_text.to_string(),
        document: document.clone(),
    };
    let json = serde_json::to_string(&revision)
        .map_err(|e| format!("Could not encode edited lyrics: {e}"))?;
    if json.len() as u64 > MAX_REVISION_BYTES {
        return Err("Edited lyrics document is too large.".into());
    }
    let path = directory.join(format!("{}.json", document.id));
    if path.exists() {
        return Err("A lyric revision already exists; try Save again.".into());
    }
    afterglow_platform_win::write_file_atomic(&path, &json)
        .map_err(|e| format!("Could not save edited lyrics: {e}"))
}

pub(crate) fn lookup(data_dir: &Path, key: &ManualTrackKey) -> Option<LyricDocument> {
    let entries = std::fs::read_dir(revision_dir(data_dir, key)).ok()?;
    let mut newest: Option<(u64, String, LyricDocument)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        if !entry
            .metadata()
            .is_ok_and(|meta| meta.len() <= MAX_REVISION_BYTES)
        {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(path) else {
            continue;
        };
        let Ok(revision) = serde_json::from_str::<ManualRevision>(&raw) else {
            continue;
        };
        if &revision.key != key || revision.document.lines.is_empty() {
            continue;
        }
        let id = revision.document.id.to_string();
        if newest.as_ref().is_none_or(|(at, previous_id, _)| {
            (revision.saved_at_ns, id.as_str()) > (*at, previous_id.as_str())
        }) {
            newest = Some((revision.saved_at_ns, id, revision.document));
        }
    }
    newest.map(|(_, _, doc)| doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use afterglow_core::models::LyricTiming;

    #[test]
    fn edited_plain_lrc_and_enhanced_lrc_validation() {
        let meta = ParseMetadata::new("Synthetic", "Test", "Edited");
        let plain = parse_edited("Silver wind\nQuiet moon", &meta).unwrap();
        assert_eq!(plain.timing, LyricTiming::Plain);
        assert_eq!(plain.lines.len(), 2);
        let lrc = parse_edited("[00:01.25]Silver wind\n[00:05.00]Quiet moon", &meta).unwrap();
        assert_eq!(lrc.timing, LyricTiming::Line);
        assert_eq!(lrc.lines[0].start, 1.25);
        let word = parse_edited(
            "[00:01.00]<00:01.00>Silver <00:01.50>wind\n[00:05.00]Quiet moon",
            &meta,
        )
        .unwrap();
        assert_eq!(word.timing, LyricTiming::Word);
        assert_eq!(word.lines[0].words.len(), 2);
        assert!(parse_edited("  ", &meta).is_err());
        assert!(parse_edited("[ti:Synthetic]\n[00:01.00]\n<00:02.00>", &meta).is_err());
        assert!(parse_edited("[00:01.00]<00:03.00>late <00:02.00>early", &meta).is_err());
        assert!(parse_edited(&"a".repeat(MAX_INPUT_BYTES + 1), &meta).is_err());
    }

    #[test]
    fn manual_revisions_persist_without_overwriting_prior_or_other_tracks() {
        let meta = ParseMetadata::new("Synthetic", "Test", "Edited");
        let first = parse_edited("Silver wind", &meta).unwrap();
        let second = parse_edited("[00:01.00]Quiet moon", &meta).unwrap();
        let folder = std::env::temp_dir().join(format!("afterglow-manual-test-{}", first.id));
        let key = ManualTrackKey::new("Synthetic", "Test", "Demo", 90.0);
        let other = ManualTrackKey::new("Synthetic", "Test", "Demo", 100.0);
        let normalized = ManualTrackKey::new(" SYNTHETIC ", " TEST ", "demo", 90.0);
        assert_eq!(key, normalized);
        assert_ne!(revision_dir(&folder, &key), revision_dir(&folder, &other));
        assert_eq!(
            revision_dir(&folder, &key),
            revision_dir(&folder, &normalized)
        );
        persist(&folder, key.clone(), "Silver wind", &first).unwrap();
        assert_eq!(lookup(&folder, &key).unwrap().id, first.id);
        assert!(lookup(&folder, &other).is_none());
        std::thread::sleep(std::time::Duration::from_millis(20));
        persist(&folder, key.clone(), "Quiet moon", &second).unwrap();
        assert_eq!(lookup(&folder, &key).unwrap().id, second.id);
        assert!(revision_dir(&folder, &key)
            .join(format!("{}.json", first.id))
            .exists());
        assert_eq!(
            std::fs::read_dir(revision_dir(&folder, &key))
                .unwrap()
                .count(),
            2
        );
        // Simulate a hash collision: a mismatched full key in this directory
        // must not displace the newest matching revision.
        let foreign = ManualRevision {
            key: other.clone(),
            saved_at_ns: u64::MAX,
            raw_text: "Different version".into(),
            document: parse_edited("Different version", &meta).unwrap(),
        };
        let foreign_path = revision_dir(&folder, &key).join("collision-fixture.json");
        std::fs::write(&foreign_path, serde_json::to_string(&foreign).unwrap()).unwrap();
        assert_eq!(lookup(&folder, &key).unwrap().id, second.id);
        assert!(lookup(&folder, &other).is_none());
        // This test owns this newly created temporary directory.
        std::fs::remove_dir_all(folder).unwrap();
    }
}
