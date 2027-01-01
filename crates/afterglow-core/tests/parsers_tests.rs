use std::fs;
use std::path::PathBuf;

use afterglow_core::parsers::{
    parse_cue_time, parse_lrc, parse_lyricsfile_yaml, parse_plain, parse_srt, parse_ttml,
    parse_ttml_time, parse_vtt, unescape_html, ParseMetadata,
};
use afterglow_core::LyricTiming;

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../Tests/Fixtures/Lyrics")
        .join(name)
}

#[test]
fn parses_real_lrc_and_plain_fixtures_from_repo() {
    let lrc_path = fixture_path("Local Artist - Sample Track.lrc");
    let lrc_raw = fs::read_to_string(&lrc_path).expect("read Sample Track.lrc fixture");
    let lrc_meta = ParseMetadata::new("Fallback", "Fallback", "Local Artist - Sample Track.lrc");
    let lrc_doc = parse_lrc(&lrc_raw, &lrc_meta);

    assert_eq!(lrc_doc.title, "Sample Track");
    assert_eq!(lrc_doc.artist, "Local Artist");
    assert_eq!(lrc_doc.timing, LyricTiming::Line);
    assert_eq!(lrc_doc.lines.len(), 2);
    assert!((lrc_doc.lines[0].start - 0.0).abs() < 1e-6);
    assert_eq!(
        lrc_doc.lines[0].text,
        "First line in the local test fixture"
    );
    assert!(lrc_doc.lines[0].words.is_empty());
    assert!((lrc_doc.lines[1].start - 3.20).abs() < 1e-6);
    assert_eq!(
        lrc_doc.lines[1].text,
        "Second line in the local test fixture"
    );
    assert!(lrc_doc.lines[1].words.is_empty());

    let plain_path = fixture_path("Local Artist - Plain Song.txt");
    let plain_raw = fs::read_to_string(&plain_path).expect("read Plain Song.txt fixture");
    let plain_meta = ParseMetadata::new(
        "Plain Song",
        "Local Artist",
        "Local Artist - Plain Song.txt",
    );
    let plain_doc = parse_plain(&plain_raw, &plain_meta);

    assert_eq!(plain_doc.title, "Plain Song");
    assert_eq!(plain_doc.artist, "Local Artist");
    assert_eq!(plain_doc.timing, LyricTiming::Plain);
    assert_eq!(plain_doc.lines.len(), 2);
    assert_eq!(plain_doc.lines[0].start, 0.0);
    assert_eq!(plain_doc.lines[0].text, "First untimed local test line");
    assert_eq!(plain_doc.lines[1].start, 0.0);
    assert_eq!(plain_doc.lines[1].text, "Second untimed local test line");
    assert!(plain_doc.lines.iter().all(|l| l.words.is_empty()));
}

#[test]
fn lrc_line_timed_parsing_and_lookup_matches_swift() {
    let meta = ParseMetadata::new("Sample", "Local", "sample.lrc");
    let doc = parse_lrc("[00:03.00]first line\n[00:06.50]second line", &meta);
    assert_eq!(doc.timing, LyricTiming::Line);
    assert_eq!(doc.lines.len(), 2);
    assert!(doc.lines.iter().all(|l| l.words.is_empty()));
    assert!(doc.line_at(2.99).is_none());
    assert_eq!(
        doc.line_at(3.0).map(|(_, l)| l.text.as_str()),
        Some("first line")
    );
    assert_eq!(
        doc.line_at(6.5).map(|(_, l)| l.text.as_str()),
        Some("second line")
    );
}

#[test]
fn lrc_word_timed_parsing_matches_swift() {
    let meta = ParseMetadata::new("Sample", "Local", "sample.lrc");
    let doc = parse_lrc("[00:10.00]<00:10.00>hello <00:10.50>world", &meta);
    assert_eq!(doc.timing, LyricTiming::Word);
    assert_eq!(doc.lines.len(), 1);
    assert_eq!(doc.lines[0].text, "hello world");
    assert_eq!(
        doc.lines[0]
            .words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>(),
        vec!["hello", "world"]
    );
    assert!((doc.lines[0].words[0].start - 10.0).abs() < 0.001);
    assert!((doc.lines[0].words[0].end.unwrap_or(-1.0) - 10.5).abs() < 0.001);
    assert!((doc.lines[0].words[1].start - 10.5).abs() < 0.001);
    // Last word on last line gets line.start + 8.0 in Swift LRCParser
    assert!((doc.lines[0].words[1].end.unwrap_or(-1.0) - 18.0).abs() < 0.001);
}

#[test]
fn lrc_repeated_timestamps_metadata_offset_and_round_trip() {
    let meta = ParseMetadata::new("wrong", "wrong", "wrong.lrc");
    let repeated = parse_lrc("[00:12.10][00:42.10]repeated line", &meta);
    assert_eq!(
        repeated.lines.iter().map(|l| l.start).collect::<Vec<_>>(),
        vec![12.1, 42.1]
    );
    assert_eq!(
        repeated
            .lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>(),
        vec!["repeated line", "repeated line"]
    );

    let with_meta = parse_lrc(
        "[ti:Recorded title]\n[ar:Recorded artist]\n[al:Recorded album]\n[00:01.00]local line",
        &meta,
    );
    assert_eq!(with_meta.title, "Recorded title");
    assert_eq!(with_meta.artist, "Recorded artist");
    assert_eq!(with_meta.album.as_deref(), Some("Recorded album"));

    let shifted = parse_lrc("[offset:500]\n[00:02.00]shifted", &meta);
    assert!((shifted.lines[0].start - 2.5).abs() < 0.001);

    // Negative offset clamps at 0.0, does not go negative
    let clamped = parse_lrc("[offset:-5000]\n[00:02.00]early", &meta);
    assert_eq!(clamped.lines[0].start, 0.0);

    // Export round-trip preserves word timestamps
    let word_doc = parse_lrc(
        "[00:10.00]<00:10.00>hello <00:10.50>world",
        &ParseMetadata::new("T", "A", "x"),
    );
    let exported = word_doc.export_lrc();
    let reparsed = parse_lrc(&exported, &ParseMetadata::new("T", "A", "y"));
    assert_eq!(reparsed.timing, LyricTiming::Word);
    assert_eq!(reparsed.lines.len(), 1);
    assert_eq!(
        reparsed.lines[0]
            .words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>(),
        vec!["hello", "world"]
    );
}

#[test]
fn lrc_edge_cases_precision_ordering_unicode_and_malformed() {
    let meta = ParseMetadata::new("T", "A", "edge.lrc");
    // Out-of-order, CRLF, millisecond precision, 3-digit minutes, blank/empty timed rows, Unicode
    let input = "[01:05.125]second\r\n[00:00.5]half\r\n[00:00.05]   \r\n[100:02.003]long\r\n[bad:xx]skip\r\n[00:01.00]నాటు నాటు\r\n";
    let doc = parse_lrc(input, &meta);
    assert_eq!(doc.lines.len(), 4);
    assert!((doc.lines[0].start - 0.5).abs() < 1e-9);
    assert_eq!(doc.lines[0].text, "half");
    assert!((doc.lines[1].start - 1.0).abs() < 1e-9);
    assert_eq!(doc.lines[1].text, "నాటు నాటు");
    assert!((doc.lines[2].start - 65.125).abs() < 1e-9);
    assert_eq!(doc.lines[2].text, "second");
    assert!((doc.lines[3].start - 6002.003).abs() < 1e-9);
    assert_eq!(doc.lines[3].text, "long");

    let empty = parse_lrc("", &meta);
    assert!(empty.lines.is_empty());
    assert_eq!(empty.timing, LyricTiming::Line);

    let plain = parse_plain("  first local line \r\n\r\n  second local line  \n", &meta);
    assert_eq!(plain.timing, LyricTiming::Plain);
    assert_eq!(
        plain
            .lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>(),
        vec!["first local line", "second local line"]
    );
}

#[test]
fn ttml_joins_syllables_and_handles_line_only_fallbacks() {
    let xml = r#"<tt><body><div><p begin="1.0" end="3.0"><span begin="1.0" end="1.4">Hel</span><span begin="1.4" end="1.8">lo</span> <span begin="2.0" end="3.0">world</span></p><p begin="5.0" end="7.0">plain timed line</p></div></body></tt>"#;
    let doc = parse_ttml(xml, &ParseMetadata::new("T", "A", "t.ttml"));
    assert_eq!(doc.timing, LyricTiming::Word);
    assert_eq!(doc.lines.len(), 2);
    assert_eq!(
        doc.lines[0]
            .words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>(),
        vec!["Hello", "world"]
    );
    assert!((doc.lines[0].words[0].end.unwrap_or(0.0) - 1.8).abs() < 0.001);
    assert!(doc.lines[1].words.is_empty());
    assert_eq!(doc.lines[1].text, "plain timed line");
}

#[test]
fn ttml_edge_cases_namespaces_html_escape_entities_and_malformed() {
    assert_eq!(unescape_html("<tt><p/></tt>"), "<tt><p/></tt>");
    assert_eq!(
        unescape_html("&lt;p begin=&quot;1s&quot;&gt;it&#39;s &amp; ok&lt;/p&gt;"),
        "<p begin=\"1s\">it's & ok</p>"
    );
    assert_eq!(parse_ttml_time(Some("1.5s")), Some(1.5));
    assert_eq!(parse_ttml_time(Some("01:02.250")), Some(62.25));
    assert_eq!(parse_ttml_time(Some("01:02:03.5")), Some(3723.5));
    assert_eq!(parse_ttml_time(Some("")), None);
    assert_eq!(parse_ttml_time(Some("bad")), None);
    assert_eq!(parse_ttml_time(None), None);

    // Namespaced elements, HTML-escaped input, XML entity in text, missing word end, Unicode
    let escaped = "&lt;tt:tt&gt;&lt;tt:body&gt;&lt;tt:p begin=&quot;00:02.000&quot; end=&quot;00:05.000&quot;&gt;&lt;tt:span begin=&quot;00:02.000&quot;&gt;rock &amp;amp; &lt;/tt:span&gt;&lt;tt:span begin=&quot;00:03.125&quot; end=&quot;00:04.500&quot;&gt;roll&lt;/tt:span&gt;&lt;/tt:p&gt;&lt;/tt:body&gt;&lt;/tt:tt&gt;";
    let doc = parse_ttml(escaped, &ParseMetadata::new("T", "A", "ns.ttml"));
    assert_eq!(doc.timing, LyricTiming::Word);
    assert_eq!(doc.lines.len(), 1);
    assert_eq!(doc.lines[0].words.len(), 2);
    assert_eq!(doc.lines[0].words[0].text, "rock &");
    assert!((doc.lines[0].words[0].end.unwrap_or(0.0) - 3.125).abs() < 1e-6);

    // Direct XML entity + Telugu + empty self-closing span
    let direct =
        r#"<tt><body><p begin="2s" end="6s"><span begin="2s" end="3s"/>ప్రేమ</p></body></tt>"#;
    let doc2 = parse_ttml(direct, &ParseMetadata::new("T", "A", "te.ttml"));
    assert_eq!(doc2.lines.len(), 1);
    assert_eq!(doc2.lines[0].text, "ప్రేమ");

    // Malformed XML does not panic
    let malformed = parse_ttml(
        "<tt><p begin=\"1.0\">unclosed",
        &ParseMetadata::new("T", "A", "bad.ttml"),
    );
    assert!(malformed.lines.is_empty());

    // Empty input does not panic
    let empty = parse_ttml("", &ParseMetadata::new("T", "A", "empty.ttml"));
    assert!(empty.lines.is_empty());
    assert_eq!(empty.timing, LyricTiming::Line);
}

#[test]
fn srt_and_vtt_preserve_honest_line_timing() {
    let srt = "1\n00:00:02,500 --> 00:00:05,000\n<i>First cue</i>\n\n2\n00:00:06,000 --> 00:00:09,000\nSecond cue\n";
    let srt_doc = parse_srt(srt, &ParseMetadata::new("T", "A", "t.srt"));
    assert_eq!(srt_doc.timing, LyricTiming::Line);
    assert_eq!(srt_doc.lines.len(), 2);
    assert_eq!(srt_doc.lines[0].text, "First cue");
    assert!((srt_doc.lines[0].start - 2.5).abs() < 0.001);
    assert!(srt_doc.lines[0].words.is_empty());

    let vtt = "WEBVTT\n\n00:10.250 --> 00:12.500\nVTT line\n";
    let vtt_doc = parse_vtt(vtt, &ParseMetadata::new("T", "A", "t.vtt"));
    assert_eq!(vtt_doc.timing, LyricTiming::Line);
    assert_eq!(vtt_doc.lines.len(), 1);
    assert!((vtt_doc.lines[0].start - 10.25).abs() < 0.001);
    assert_eq!(vtt_doc.lines[0].text, "VTT line");
}

#[test]
fn srt_and_vtt_edge_cases_multiline_note_ids_ordering_and_malformed() {
    assert_eq!(parse_cue_time("00:01:02,345"), Some(62.345));
    assert_eq!(parse_cue_time("10.250"), None);
    assert_eq!(parse_cue_time("bad:time"), None);

    // Out-of-order SRT, CRLF, multiline cue, empty block, malformed block, Unicode
    let srt = "2\r\n00:00:08,125 --> 00:00:10,000\r\nLine two\r\ncontinued\r\n\r\n99\r\nnot a timestamp\r\n\r\n1\r\n00:00:01,005 --> 00:00:03,000\r\n<b>केसरिया</b>\r\n\r\n\r\n3\r\n00:00:12,000 --> 00:00:14,000\r\n   \r\n";
    let srt_doc = parse_srt(srt, &ParseMetadata::new("T", "A", "edge.srt"));
    assert_eq!(srt_doc.lines.len(), 2);
    assert!((srt_doc.lines[0].start - 1.005).abs() < 1e-9);
    assert_eq!(srt_doc.lines[0].text, "केसरिया");
    assert!((srt_doc.lines[1].start - 8.125).abs() < 1e-9);
    assert_eq!(srt_doc.lines[1].text, "Line two continued");

    // WebVTT with metadata header, NOTE block, cue ID, settings, and inline word tags stripped
    let vtt = "WEBVTT - Sample Header\n\nNOTE this is a comment block\nwith no timing\n\ncue-2\n00:15.500 --> 00:18.000 align:start\n<c.active>Hello</c> <00:16.000>world\n\ncue-1\n00:02.000 --> 00:04.000\nFirst line\nsecond row\n";
    let vtt_doc = parse_vtt(vtt, &ParseMetadata::new("T", "A", "edge.vtt"));
    assert_eq!(vtt_doc.timing, LyricTiming::Line);
    assert_eq!(vtt_doc.lines.len(), 2);
    assert!((vtt_doc.lines[0].start - 2.0).abs() < 1e-9);
    assert_eq!(vtt_doc.lines[0].text, "First line second row");
    assert!((vtt_doc.lines[1].start - 15.5).abs() < 1e-9);
    assert_eq!(vtt_doc.lines[1].text, "Hello world");
    assert!(vtt_doc.lines.iter().all(|l| l.words.is_empty()));

    assert!(parse_srt("", &ParseMetadata::new("T", "A", "e.srt"))
        .lines
        .is_empty());
    assert!(
        parse_vtt("WEBVTT\n\n", &ParseMetadata::new("T", "A", "e.vtt"))
            .lines
            .is_empty()
    );
}

#[test]
fn lyricsfile_yaml_merges_syllables_and_preserves_timestamps() {
    let yaml = r#"version: "1.0"
lines:
- text: "I've been long enough"
  start_ms: 1000
  end_ms: 3000
  words:
  - text: "I've "
    start_ms: 1000
    end_ms: 1400
  - text: 'been '
    start_ms: 1400
    end_ms: 1800
  - text: "long "
    start_ms: 1800
    end_ms: 2200
  - text: e
    start_ms: 2200
    end_ms: 2400
  - text: "nough "
    start_ms: 2400
    end_ms: 3000
"#;
    let doc = parse_lyricsfile_yaml(yaml, &ParseMetadata::new("Test", "Artist", "LRCLIB #1"))
        .expect("valid lyricsfile YAML");
    assert_eq!(doc.timing, LyricTiming::Word);
    assert_eq!(doc.lines.len(), 1);
    assert_eq!(doc.lines[0].text, "I've been long enough");
    assert_eq!(
        doc.lines[0]
            .words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>(),
        vec!["I've", "been", "long", "enough"]
    );
    assert!((doc.lines[0].words[3].start - 2.2).abs() < 0.001);
    assert!((doc.lines[0].words[3].end.unwrap_or(0.0) - 3.0).abs() < 0.001);
}

#[test]
fn lyricsfile_yaml_edge_cases_quotes_comments_ordering_and_invalid() {
    // Comments, out-of-order lines, single-quote escaping, double-quote escaping, missing text, missing end_ms, Unicode
    let yaml = r#"# leading comment
version: "1.0"
lines:
- start_ms: 5000
  words:
  - text: 'it''s '
    start_ms: 5000
  - text: "a \"test\""
    start_ms: 5500
- text: "నాటు నాటు"
  start_ms: 1000
  end_ms: 2500
  words:
  - text: "నాటు "
    start_ms: 1000
    end_ms: 1700
  - text: "నాటు"
    start_ms: 1700
    end_ms: 2500
"#;
    let doc = parse_lyricsfile_yaml(yaml, &ParseMetadata::new("T", "A", "LRCLIB #2"))
        .expect("valid edge YAML");
    assert_eq!(doc.lines.len(), 2);
    assert!((doc.lines[0].start - 1.0).abs() < 1e-9);
    assert_eq!(doc.lines[0].text, "నాటు నాటు");
    assert!((doc.lines[1].start - 5.0).abs() < 1e-9);
    // Missing line text reconstructed from merged words
    assert_eq!(doc.lines[1].text, "it's a \"test\"");
    assert!((doc.lines[1].words[0].end.unwrap_or(0.0) - 5.5).abs() < 1e-9);
    // Missing word end on last word falls back to line_end (5.0 + 4.0 = 9.0)
    assert!((doc.lines[1].words[1].end.unwrap_or(0.0) - 9.0).abs() < 1e-9);

    // Line-only YAML without timed words returns None (matches Swift LyricsFileParser)
    let no_words = "lines:\n- text: \"no words\"\n  start_ms: 1000\n";
    assert!(parse_lyricsfile_yaml(no_words, &ParseMetadata::new("T", "A", "x")).is_none());

    // Empty / missing lines: / malformed return None without panicking
    assert!(parse_lyricsfile_yaml("", &ParseMetadata::new("T", "A", "x")).is_none());
    assert!(parse_lyricsfile_yaml(
        "version: 1.0\nfoo: bar\n",
        &ParseMetadata::new("T", "A", "x")
    )
    .is_none());
    assert!(parse_lyricsfile_yaml(
        "lines:\n- text: \"broken\"\n  start_ms: not_a_num\n  words:\n  - text: hi\n    start_ms: bad\n",
        &ParseMetadata::new("T", "A", "x")
    )
    .is_none());
}
