use std::sync::LazyLock;

use regex::{Captures, Regex};
use uuid::Uuid;

use crate::models::{LyricDocument, LyricLine, LyricTiming, LyricWord};

use super::{split_newlines, trim_horizontal_ws, ParseMetadata};

static LINE_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[(\d{1,3}):(\d{2})(?:\.(\d{1,3}))?\]").expect("valid LRC regex")
});

static WORD_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<(\d{1,3}):(\d{2})(?:\.(\d{1,3}))?>").expect("valid word regex"));

static OFFSET_META_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?im)^\[offset:([^\]]+)\]").expect("valid offset metadata regex")
});

static TI_META_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?im)^\[ti:([^\]]+)\]").expect("valid ti metadata regex"));

static AR_META_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?im)^\[ar:([^\]]+)\]").expect("valid ar metadata regex"));

static AL_META_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?im)^\[al:([^\]]+)\]").expect("valid al metadata regex"));

/// Parses LRC and enhanced word-timed LRC lyrics matching Swift `LRCParser.parse(...)`.
pub fn parse_lrc(source: &str, meta: &ParseMetadata<'_>) -> LyricDocument {
    let mut parsed: Vec<LyricLine> = Vec::new();
    let offset_ms = extract_metadata(&OFFSET_META_REGEX, source)
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.0);
    let offset_seconds = offset_ms / 1000.0;

    for row in split_newlines(source) {
        let line_matches: Vec<Captures<'_>> = LINE_REGEX.captures_iter(row).collect();
        if line_matches.is_empty() {
            continue;
        }
        let stripped_line = LINE_REGEX.replace_all(row, "");
        let lyric_text = trim_horizontal_ws(&stripped_line);
        if lyric_text.is_empty() {
            continue;
        }

        let word_matches: Vec<Captures<'_>> = WORD_REGEX.captures_iter(lyric_text).collect();
        let clean_text = trim_horizontal_ws(&WORD_REGEX.replace_all(lyric_text, "")).to_string();

        for line_match in &line_matches {
            let start = (parse_timestamp_captures(line_match) + offset_seconds).max(0.0);
            let mut words: Vec<LyricWord> = Vec::new();

            if !word_matches.is_empty() {
                for (index, word_match) in word_matches.iter().enumerate() {
                    let Some(full) = word_match.get(0) else {
                        continue;
                    };
                    let mark_time =
                        (parse_timestamp_captures(word_match) + offset_seconds).max(0.0);
                    let content_start = full.end();
                    let next_start = word_matches
                        .get(index + 1)
                        .and_then(|m| m.get(0))
                        .map(|m| m.start())
                        .unwrap_or(lyric_text.len());
                    if next_start >= content_start {
                        let content = trim_horizontal_ws(&lyric_text[content_start..next_start]);
                        if !content.is_empty() {
                            words.push(LyricWord::new(content, mark_time, None));
                        }
                    }
                }
            }

            parsed.push(LyricLine::new(start, clean_text.clone(), words));
        }
    }

    parsed.sort_by(|a, b| a.start.total_cmp(&b.start));
    let count = parsed.len();
    for index in 0..count {
        let line_end = if index + 1 < count {
            parsed[index + 1].start
        } else {
            parsed[index].start + 8.0
        };
        let word_count = parsed[index].words.len();
        for word_index in 0..word_count {
            let next_end = if word_index + 1 < word_count {
                parsed[index].words[word_index + 1].start
            } else {
                line_end
            };
            parsed[index].words[word_index].end = Some(next_end);
        }
    }

    let resolved_title =
        extract_metadata(&TI_META_REGEX, source).unwrap_or_else(|| meta.title.to_string());
    let resolved_artist =
        extract_metadata(&AR_META_REGEX, source).unwrap_or_else(|| meta.artist.to_string());
    let resolved_album =
        extract_metadata(&AL_META_REGEX, source).or_else(|| meta.album.map(str::to_string));
    let timing = if parsed.iter().any(|line| !line.words.is_empty()) {
        LyricTiming::Word
    } else {
        LyricTiming::Line
    };

    LyricDocument {
        id: Uuid::new_v4(),
        title: resolved_title,
        artist: resolved_artist,
        source_name: meta.source_name.to_string(),
        lines: parsed,
        timing,
        album: resolved_album,
        duration: meta.duration,
        track_identifier: meta.track_identifier.map(str::to_string),
        isrc: meta.isrc.map(str::to_string),
    }
}

/// Parses untimed plain-text lyrics matching Swift `LRCParser.parsePlain(...)`.
pub fn parse_plain(source: &str, meta: &ParseMetadata<'_>) -> LyricDocument {
    let lines = split_newlines(source)
        .into_iter()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| LyricLine::new(0.0, line, Vec::new()))
        .collect();

    LyricDocument {
        id: Uuid::new_v4(),
        title: meta.title.to_string(),
        artist: meta.artist.to_string(),
        source_name: meta.source_name.to_string(),
        lines,
        timing: LyricTiming::Plain,
        album: meta.album.map(str::to_string),
        duration: meta.duration,
        track_identifier: meta.track_identifier.map(str::to_string),
        isrc: meta.isrc.map(str::to_string),
    }
}

fn extract_metadata(regex: &Regex, source: &str) -> Option<String> {
    let value = regex
        .captures(source)
        .and_then(|caps| caps.get(1))
        .map(|m| m.as_str().trim())?;
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn parse_timestamp_captures(caps: &Captures<'_>) -> f64 {
    let minute = caps
        .get(1)
        .and_then(|m| m.as_str().parse::<f64>().ok())
        .unwrap_or(0.0);
    let second = caps
        .get(2)
        .and_then(|m| m.as_str().parse::<f64>().ok())
        .unwrap_or(0.0);
    let millis = caps
        .get(3)
        .map(|m| m.as_str())
        .filter(|frac| !frac.is_empty())
        .and_then(|frac| format!("0.{frac}").parse::<f64>().ok())
        .unwrap_or(0.0);
    minute * 60.0 + second + millis
}
