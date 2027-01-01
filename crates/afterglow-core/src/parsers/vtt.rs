use std::sync::LazyLock;

use regex::Regex;

use crate::models::LyricDocument;

use super::srt::parse_cues;
use super::ParseMetadata;

static WEBVTT_HEADER_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^WEBVTT[^\n]*\n").expect("valid WEBVTT header regex"));

/// Parses WebVTT subtitle lyrics matching Swift `SubtitleLyricsParser.parseVTT(...)`.
/// Strips the `WEBVTT` header and delegates cue extraction to the shared cue parser,
/// preserving honest line-level timing (no fabricated word timestamps).
pub fn parse_vtt(source: &str, meta: &ParseMetadata<'_>) -> LyricDocument {
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let stripped = WEBVTT_HEADER_REGEX.replace_all(&normalized, "");
    parse_cues(&stripped, meta)
}
