pub mod lrc;
pub mod srt;
pub mod ttml;
pub mod vtt;
pub mod yaml;

pub use lrc::{parse_lrc, parse_plain};
pub use srt::{parse_cue_time, parse_srt};
pub use ttml::{parse_ttml, parse_ttml_time, unescape_html};
pub use vtt::parse_vtt;
pub use yaml::parse_lyricsfile_yaml;

/// Optional document metadata passed to parsers when source tags do not override it.
#[derive(Debug, Clone, Default)]
pub struct ParseMetadata<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub source_name: &'a str,
    pub album: Option<&'a str>,
    pub duration: Option<f64>,
    pub track_identifier: Option<&'a str>,
    pub isrc: Option<&'a str>,
}

impl<'a> ParseMetadata<'a> {
    pub fn new(title: &'a str, artist: &'a str, source_name: &'a str) -> Self {
        Self {
            title,
            artist,
            source_name,
            album: None,
            duration: None,
            track_identifier: None,
            isrc: None,
        }
    }
}

/// Splits text on `\r\n`, `\n`, and `\r` (and Unicode line separators U+0085, U+2028, U+2029)
/// to mirror Swift `String.components(separatedBy: .newlines)`.
pub(crate) fn split_newlines(source: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch_len = if bytes[i] == b'\r' {
            parts.push(&source[start..i]);
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                2
            } else {
                1
            }
        } else if bytes[i] == b'\n' {
            parts.push(&source[start..i]);
            1
        } else {
            let Some(ch) = source[i..].chars().next() else {
                break;
            };
            if matches!(ch, '\u{0085}' | '\u{2028}' | '\u{2029}') {
                parts.push(&source[start..i]);
                ch.len_utf8()
            } else {
                i += ch.len_utf8();
                continue;
            }
        };
        i += ch_len;
        start = i;
    }
    parts.push(&source[start..]);
    parts
}

/// Mirrors Swift `trimmingCharacters(in: .whitespaces)` (spaces and tabs, preserving other text).
pub(crate) fn trim_horizontal_ws(s: &str) -> &str {
    s.trim_matches(|c: char| matches!(c, ' ' | '\t'))
}
