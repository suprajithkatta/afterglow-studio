use uuid::Uuid;

use crate::models::{LyricDocument, LyricLine, LyricTiming, LyricWord};

use super::{split_newlines, trim_horizontal_ws, ParseMetadata};

/// Parses LRCLIB `lyricsfile` YAML word-sync payloads matching Swift `LyricsFileParser.parse(...)`.
/// Uses the same custom indentation-aware state machine as the original Swift implementation
/// rather than a generic YAML deserializer, preserving exact syllable-merging and fallback rules.
pub fn parse_lyricsfile_yaml(source: &str, meta: &ParseMetadata<'_>) -> Option<LyricDocument> {
    let mut parsed_lines: Vec<LyricLine> = Vec::new();

    let mut in_lines = false;
    let mut in_words = false;
    let mut current_line_text = String::new();
    let mut current_line_start: Option<f64> = None;
    let mut current_line_end: Option<f64> = None;
    let mut current_words: Vec<(String, f64, Option<f64>)> = Vec::new();
    let mut active_word_text: Option<String> = None;
    let mut active_word_start: Option<f64> = None;
    let mut active_word_end: Option<f64> = None;

    let flush_word = |active_text: &mut Option<String>,
                      active_start: &mut Option<f64>,
                      active_end: &mut Option<f64>,
                      words: &mut Vec<(String, f64, Option<f64>)>| {
        if let (Some(text), Some(start)) = (active_text.take(), active_start.take()) {
            words.push((text, start, active_end.take()));
        } else {
            *active_text = None;
            *active_start = None;
            *active_end = None;
        }
    };

    let flush_line = |active_text: &mut Option<String>,
                      active_start: &mut Option<f64>,
                      active_end: &mut Option<f64>,
                      words: &mut Vec<(String, f64, Option<f64>)>,
                      line_text: &mut String,
                      line_start: &mut Option<f64>,
                      line_end: &mut Option<f64>,
                      in_words_flag: &mut bool,
                      out_lines: &mut Vec<LyricLine>| {
        flush_word(active_text, active_start, active_end, words);
        let Some(start) = line_start.take() else {
            line_text.clear();
            *line_end = None;
            words.clear();
            *in_words_flag = false;
            return;
        };
        let end = line_end.take().unwrap_or(start + 4.0);
        let merged_words = merge_syllable_words(words, end);
        let fallback_text = line_text.trim();
        let resolved_text = if fallback_text.is_empty() {
            merged_words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            fallback_text.to_string()
        };
        if !resolved_text.is_empty() {
            out_lines.push(LyricLine::new(start, resolved_text, merged_words));
        }
        line_text.clear();
        words.clear();
        *in_words_flag = false;
    };

    for row in split_newlines(source) {
        let trimmed = trim_horizontal_ws(row);
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !in_lines {
            if trimmed == "lines:" {
                in_lines = true;
            }
            continue;
        }

        if let Some(rest) = row.strip_prefix("- ") {
            flush_line(
                &mut active_word_text,
                &mut active_word_start,
                &mut active_word_end,
                &mut current_words,
                &mut current_line_text,
                &mut current_line_start,
                &mut current_line_end,
                &mut in_words,
                &mut parsed_lines,
            );
            let remainder = trim_horizontal_ws(rest);
            if let Some(value) = scalar_value("text", remainder) {
                current_line_text = value;
            } else if let Some(value) = double_value("start_ms", remainder) {
                current_line_start = Some(value / 1000.0);
            }
            continue;
        }

        if let Some(rest) = row.strip_prefix("  - ") {
            flush_word(
                &mut active_word_text,
                &mut active_word_start,
                &mut active_word_end,
                &mut current_words,
            );
            in_words = true;
            let remainder = trim_horizontal_ws(rest);
            if let Some(value) = scalar_value("text", remainder) {
                active_word_text = Some(value);
            } else if let Some(value) = double_value("start_ms", remainder) {
                active_word_start = Some(value / 1000.0);
            } else if let Some(value) = double_value("end_ms", remainder) {
                active_word_end = Some(value / 1000.0);
            }
            continue;
        }

        if in_words && row.starts_with("    ") {
            if let Some(value) = scalar_value("text", trimmed) {
                active_word_text = Some(value);
            } else if let Some(value) = double_value("start_ms", trimmed) {
                active_word_start = Some(value / 1000.0);
            } else if let Some(value) = double_value("end_ms", trimmed) {
                active_word_end = Some(value / 1000.0);
            }
            continue;
        }

        if row.starts_with("  ") {
            if trimmed == "words:" {
                in_words = true;
            } else {
                flush_word(
                    &mut active_word_text,
                    &mut active_word_start,
                    &mut active_word_end,
                    &mut current_words,
                );
                in_words = false;
                if let Some(value) = scalar_value("text", trimmed) {
                    current_line_text = value;
                } else if let Some(value) = double_value("start_ms", trimmed) {
                    current_line_start = Some(value / 1000.0);
                } else if let Some(value) = double_value("end_ms", trimmed) {
                    current_line_end = Some(value / 1000.0);
                }
            }
        }
    }

    flush_line(
        &mut active_word_text,
        &mut active_word_start,
        &mut active_word_end,
        &mut current_words,
        &mut current_line_text,
        &mut current_line_start,
        &mut current_line_end,
        &mut in_words,
        &mut parsed_lines,
    );

    parsed_lines.sort_by(|a, b| a.start.total_cmp(&b.start));
    if parsed_lines.is_empty() || !parsed_lines.iter().any(|line| !line.words.is_empty()) {
        return None;
    }

    let line_count = parsed_lines.len();
    for line_index in 0..line_count {
        let next_start = if line_index + 1 < line_count {
            parsed_lines[line_index + 1].start
        } else {
            parsed_lines[line_index].start + 6.0
        };
        let word_count = parsed_lines[line_index].words.len();
        for word_index in 0..word_count {
            if parsed_lines[line_index].words[word_index].end.is_none() {
                let inferred = if word_index + 1 < word_count {
                    parsed_lines[line_index].words[word_index + 1].start
                } else {
                    next_start
                };
                parsed_lines[line_index].words[word_index].end = Some(inferred);
            }
        }
    }

    Some(LyricDocument {
        id: Uuid::new_v4(),
        title: meta.title.to_string(),
        artist: meta.artist.to_string(),
        source_name: meta.source_name.to_string(),
        lines: parsed_lines,
        timing: LyricTiming::Word,
        album: meta.album.map(str::to_string),
        duration: meta.duration,
        track_identifier: meta.track_identifier.map(str::to_string),
        isrc: meta.isrc.map(str::to_string),
    })
}

fn merge_syllable_words(raw_words: &[(String, f64, Option<f64>)], line_end: f64) -> Vec<LyricWord> {
    let mut merged: Vec<LyricWord> = Vec::new();
    let mut previous_had_trailing_space = true;

    for (index, (raw, start, end)) in raw_words.iter().enumerate() {
        let starts_with_space = raw.chars().next().is_some_and(char::is_whitespace);
        let ends_with_space = raw.chars().last().is_some_and(char::is_whitespace);
        let clean = raw.trim();
        if clean.is_empty() {
            previous_had_trailing_space = true;
            continue;
        }
        let inferred_end = end.unwrap_or_else(|| {
            raw_words
                .get(index + 1)
                .map(|(_, next_start, _)| *next_start)
                .unwrap_or(line_end)
        });
        let safe_end = start.max(inferred_end);
        if !previous_had_trailing_space && !starts_with_space && !merged.is_empty() {
            if let Some(last) = merged.last_mut() {
                last.text.push_str(clean);
                let prev_end = last.end.unwrap_or(safe_end);
                last.end = Some(prev_end.max(safe_end));
            }
        } else {
            merged.push(LyricWord::new(clean, *start, Some(safe_end)));
        }
        previous_had_trailing_space = ends_with_space;
    }

    merged
}

fn scalar_value(key: &str, line: &str) -> Option<String> {
    let after_key = line.strip_prefix(key)?;
    let rest = after_key.strip_prefix(':')?;
    let raw = trim_horizontal_ws(rest);
    if raw.is_empty() {
        return Some(String::new());
    }
    if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        return Some(unescape_double_quoted_yaml(&raw[1..raw.len() - 1]));
    }
    if raw.len() >= 2 && raw.starts_with('\'') && raw.ends_with('\'') {
        return Some(raw[1..raw.len() - 1].replace("''", "'"));
    }
    Some(raw.to_string())
}

fn double_value(key: &str, line: &str) -> Option<f64> {
    let value = scalar_value(key, line)?;
    let parsed = value.parse::<f64>().ok()?;
    if parsed.is_finite() {
        Some(parsed)
    } else {
        None
    }
}

fn unescape_double_quoted_yaml(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            result.push(ch);
            continue;
        }
        let Some(escaped) = chars.next() else {
            break;
        };
        match escaped {
            '"' => result.push('"'),
            '\\' => result.push('\\'),
            'n' => result.push('\n'),
            't' => result.push('\t'),
            'r' => result.push('\r'),
            other => result.push(other),
        }
    }
    result
}
