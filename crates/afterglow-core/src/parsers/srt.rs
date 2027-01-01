use std::sync::LazyLock;

use regex::Regex;
use uuid::Uuid;

use crate::models::{LyricDocument, LyricLine, LyricTiming};

use super::ParseMetadata;

static TIMING_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"((?:\d{1,2}:)?\d{2}:\d{2}[.,]\d{1,3})\s*-->\s*((?:\d{1,2}:)?\d{2}:\d{2}[.,]\d{1,3})",
    )
    .expect("valid cue timing regex")
});

static TAG_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[^>]+>").expect("valid cue tag regex"));

/// Parses SRT subtitle lyrics preserving honest line timing matching Swift `SubtitleLyricsParser.parseSRT(...)`.
pub fn parse_srt(source: &str, meta: &ParseMetadata<'_>) -> LyricDocument {
    parse_cues(source, meta)
}

/// Parses cue time strings (`mm:ss.mmm` or `hh:mm:ss,mmm`) matching Swift `SubtitleLyricsParser.parseCueTime(...)`.
pub fn parse_cue_time(raw: &str) -> Option<f64> {
    let normalized = raw.trim().replace(',', ".");
    let parts: Vec<&str> = normalized.split(':').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    let mut total = 0.0;
    for part in parts {
        let value = part.parse::<f64>().ok()?;
        total = total * 60.0 + value;
    }
    if total.is_finite() {
        Some(total)
    } else {
        None
    }
}

/// Shared cue block parser matching Swift `SubtitleLyricsParser.parseCues(...)`.
pub(crate) fn parse_cues(source: &str, meta: &ParseMetadata<'_>) -> LyricDocument {
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<LyricLine> = Vec::new();

    for block in normalized.split("\n\n") {
        let rows: Vec<&str> = block
            .split('\n')
            .map(|row| row.trim_matches(|c: char| matches!(c, ' ' | '\t')))
            .filter(|row| !row.is_empty())
            .collect();

        let Some(timing_index) = rows.iter().position(|row| TIMING_REGEX.is_match(row)) else {
            continue;
        };
        let timing_row = rows[timing_index];
        let Some(caps) = TIMING_REGEX.captures(timing_row) else {
            continue;
        };
        let Some(start_str) = caps.get(1).map(|m| m.as_str()) else {
            continue;
        };
        let Some(start) = parse_cue_time(start_str) else {
            continue;
        };

        let cleaned = rows[timing_index + 1..]
            .iter()
            .map(|row| {
                let stripped = TAG_REGEX.replace_all(row, "");
                stripped
                    .trim_matches(|c: char| matches!(c, ' ' | '\t'))
                    .to_string()
            })
            .filter(|row| !row.is_empty())
            .collect::<Vec<_>>()
            .join(" ");

        if cleaned.is_empty() {
            continue;
        }
        lines.push(LyricLine::new(start, cleaned, Vec::new()));
    }

    lines.sort_by(|a, b| a.start.total_cmp(&b.start));

    LyricDocument {
        id: Uuid::new_v4(),
        title: meta.title.to_string(),
        artist: meta.artist.to_string(),
        source_name: meta.source_name.to_string(),
        lines,
        timing: LyricTiming::Line,
        album: meta.album.map(str::to_string),
        duration: meta.duration,
        track_identifier: meta.track_identifier.map(str::to_string),
        isrc: meta.isrc.map(str::to_string),
    }
}
