use quick_xml::events::Event;
use quick_xml::Reader;
use uuid::Uuid;

use crate::models::{LyricDocument, LyricLine, LyricTiming, LyricWord};

use super::ParseMetadata;

// Lyric XML is small in practice. These bounds also protect callers that
// supply TTML directly rather than through the HTTP and sidecar size limits.
const MAX_TTML_BYTES: usize = 2 * 1024 * 1024;
const MAX_TTML_DEPTH: usize = 128;
const MAX_TTML_ATTRIBUTES: usize = 256;
const MAX_TTML_EVENTS: usize = 100_000;

/// Parses TTML syllable/word/line-timed XML lyrics matching Swift `TTMLParser.parse(...)`.
pub fn parse_ttml(source: &str, meta: &ParseMetadata<'_>) -> LyricDocument {
    let state = parse_ttml_state(source).unwrap_or_default();
    let timing = if state.saw_timed_words {
        LyricTiming::Word
    } else {
        LyricTiming::Line
    };

    LyricDocument {
        id: Uuid::new_v4(),
        title: meta.title.to_string(),
        artist: meta.artist.to_string(),
        source_name: meta.source_name.to_string(),
        lines: state.lines,
        timing,
        album: meta.album.map(str::to_string),
        duration: meta.duration,
        track_identifier: meta.track_identifier.map(str::to_string),
        isrc: meta.isrc.map(str::to_string),
    }
}

fn parse_ttml_state(source: &str) -> Option<TtmlState> {
    if source.len() > MAX_TTML_BYTES {
        return None;
    }
    let xml = unescape_html(source);
    let mut reader = Reader::from_str(&xml);
    reader.config_mut().trim_text(false);

    let mut state = TtmlState::default();
    let mut depth = 0usize;
    // quick-xml 0.42 returns UTF-8 text and separates character/entity
    // references into GeneralRef events. Resolve only XML's predefined and
    // numeric references; never process a DTD or external entity.
    for _ in 0..MAX_TTML_EVENTS {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                depth += 1;
                if depth > MAX_TTML_DEPTH || !bounded_attributes(e) {
                    return None;
                }
                state.on_start(e.local_name().as_ref(), e);
            }
            Ok(Event::Empty(ref e)) => {
                if depth >= MAX_TTML_DEPTH || !bounded_attributes(e) {
                    return None;
                }
                let local = e.local_name();
                state.on_start(local.as_ref(), e);
                state.on_end(local.as_ref());
            }
            Ok(Event::Text(e)) => state.on_text(e.as_ref()),
            Ok(Event::CData(e)) => state.on_text(e.as_ref()),
            Ok(Event::GeneralRef(e)) => {
                if let Ok(Some(ch)) = e.resolve_char_ref() {
                    state.on_text(ch.encode_utf8(&mut [0; 4]));
                } else if let Some(text) = quick_xml::escape::resolve_xml_entity(e.as_ref()) {
                    state.on_text(text);
                } else {
                    // Undefined or malformed entities must not render partial
                    // lyrics or trigger external resolution.
                    return None;
                }
            }
            Ok(Event::End(ref e)) => {
                depth = depth.saturating_sub(1);
                state.on_end(e.local_name().as_ref());
            }
            Ok(Event::DocType(_)) => return None,
            Ok(Event::Eof) | Err(_) => return Some(state),
            _ => {}
        }
    }
    None
}

fn bounded_attributes(e: &quick_xml::events::BytesStart<'_>) -> bool {
    e.attributes()
        .take(MAX_TTML_ATTRIBUTES + 1)
        .enumerate()
        .all(|(index, attr)| index < MAX_TTML_ATTRIBUTES && attr.is_ok())
}

/// Unescapes HTML-escaped XML only when input does not already start with `<`,
/// matching Swift `TTMLParser.unescapeHTML(...)`.
pub fn unescape_html(text: &str) -> String {
    if text.trim().starts_with('<') {
        return text.to_string();
    }
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&amp;", "&")
}

/// Parses TTML timestamps (`1.5`, `1.5s`, `mm:ss.fff`, `hh:mm:ss.fff`),
/// matching Swift `TTMLParser.parseTime(...)`.
pub fn parse_ttml_time(raw: Option<&str>) -> Option<f64> {
    let mut text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(stripped) = text.strip_suffix('s') {
        text = stripped;
    }
    if text.is_empty() {
        return None;
    }
    let mut total = 0.0;
    for part in text.split(':') {
        let value = part.parse::<f64>().ok()?;
        total = total * 60.0 + value;
    }
    if total.is_finite() {
        Some(total)
    } else {
        None
    }
}

fn attr_value(e: &quick_xml::events::BytesStart<'_>, target: &str) -> Option<String> {
    for attr in e.attributes().flatten() {
        if attr.key.as_ref() == target {
            if let Ok(val) = attr.normalized_value(quick_xml::XmlVersion::Implicit1_0) {
                return Some(val.into_owned());
            }
        }
    }
    None
}

#[derive(Default)]
struct TtmlState {
    lines: Vec<LyricLine>,
    saw_timed_words: bool,
    in_line: bool,
    line_start: f64,
    line_end: f64,
    line_words: Vec<LyricWord>,
    line_text: String,
    word_start: Option<f64>,
    word_end: Option<f64>,
    word_text: String,
    space_before_next_word: bool,
}

impl TtmlState {
    fn on_start(&mut self, name: &str, e: &quick_xml::events::BytesStart<'_>) {
        if name == "p" {
            self.in_line = true;
            self.line_start = parse_ttml_time(attr_value(e, "begin").as_deref()).unwrap_or(0.0);
            self.line_end =
                parse_ttml_time(attr_value(e, "end").as_deref()).unwrap_or(self.line_start + 4.0);
            self.line_words.clear();
            self.line_text.clear();
            self.word_start = None;
            self.word_end = None;
            self.word_text.clear();
            self.space_before_next_word = true;
        } else if name == "span" && self.in_line {
            if let Some(begin) = parse_ttml_time(attr_value(e, "begin").as_deref()) {
                self.word_start = Some(begin);
                self.word_end = parse_ttml_time(attr_value(e, "end").as_deref());
                self.word_text.clear();
            }
        }
    }

    fn on_text(&mut self, text: &str) {
        if !self.in_line {
            return;
        }
        if self.word_start.is_some() {
            self.word_text.push_str(text);
        } else {
            self.line_text.push_str(text);
            if text.chars().any(char::is_whitespace) {
                self.space_before_next_word = true;
            }
        }
    }

    fn on_end(&mut self, name: &str) {
        if name == "span" {
            if let Some(start) = self.word_start {
                self.finish_word(start);
                self.word_start = None;
                self.word_end = None;
            }
        } else if name == "p" && self.in_line {
            if !self.line_words.is_empty() {
                self.saw_timed_words = true;
                let count = self.line_words.len();
                for index in 0..count {
                    if self.line_words[index].end.is_none() {
                        self.line_words[index].end = if index + 1 < count {
                            Some(self.line_words[index + 1].start)
                        } else {
                            Some(self.line_end)
                        };
                    }
                }
                let joined = self
                    .line_words
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                let words = std::mem::take(&mut self.line_words);
                self.lines
                    .push(LyricLine::new(self.line_start, joined, words));
            } else {
                let clean = self.line_text.trim();
                if !clean.is_empty() {
                    self.lines
                        .push(LyricLine::new(self.line_start, clean, Vec::new()));
                }
            }
            self.in_line = false;
        }
    }

    fn finish_word(&mut self, start: f64) {
        let starts_with_space = self
            .word_text
            .chars()
            .next()
            .is_some_and(char::is_whitespace);
        let ends_with_space = self
            .word_text
            .chars()
            .last()
            .is_some_and(char::is_whitespace);
        let trimmed = self.word_text.trim();
        if trimmed.is_empty() {
            self.space_before_next_word = true;
            return;
        }
        if !self.space_before_next_word && !starts_with_space && !self.line_words.is_empty() {
            if let Some(last) = self.line_words.last_mut() {
                last.text.push_str(trimmed);
                if let Some(end) = self.word_end {
                    last.end = Some(end);
                }
            }
        } else {
            self.line_words
                .push(LyricWord::new(trimmed, start, self.word_end));
        }
        self.space_before_next_word = ends_with_space;
    }
}

#[cfg(test)]
mod security_tests {
    use super::*;

    #[test]
    fn ttml_upgrade_preserves_word_timing_namespaces_numeric_and_named_entities() {
        let meta = ParseMetadata::new("Fixture", "QA", "synthetic.ttml");
        let xml = r#"<tt:tt xmlns:tt="http://www.w3.org/ns/ttml"><tt:body><tt:p begin="1s" end="2s"><tt:span begin="1s" end="1.5s">A&amp;B</tt:span> <tt:span begin="1.5s" end="2s">&#x1F680;<![CDATA[!]]></tt:span></tt:p></tt:body></tt:tt>"#;
        let doc = parse_ttml(xml, &meta);
        assert_eq!(doc.timing, LyricTiming::Word);
        assert_eq!(doc.lines.len(), 1);
        assert_eq!(doc.lines[0].text, "A&B 🚀!");
        assert_eq!(doc.lines[0].words[0].start, 1.0);
        assert_eq!(doc.lines[0].words[1].start, 1.5);
    }

    #[test]
    fn ttml_rejects_oversized_document_depth_attribute_count_and_dtd() {
        let meta = ParseMetadata::new("Fixture", "QA", "synthetic.ttml");
        assert!(parse_ttml(&"a".repeat(MAX_TTML_BYTES + 1), &meta)
            .lines
            .is_empty());
        let nested = format!(
            "{}<p begin=\"1s\">test</p>{}",
            "<x>".repeat(MAX_TTML_DEPTH + 1),
            "</x>".repeat(MAX_TTML_DEPTH + 1)
        );
        assert!(parse_ttml(&nested, &meta).lines.is_empty());
        let attrs = (0..=MAX_TTML_ATTRIBUTES)
            .map(|n| format!(" a{n}=\"v\""))
            .collect::<String>();
        let too_many = format!("<tt{attrs}><p begin=\"1s\">test</p></tt>");
        assert!(parse_ttml(&too_many, &meta).lines.is_empty());
        let dtd = r#"<!DOCTYPE tt [<!ENTITY custom "unsafe">]><tt><p begin="1s">&custom;</p></tt>"#;
        assert!(parse_ttml(dtd, &meta).lines.is_empty());
    }
}
