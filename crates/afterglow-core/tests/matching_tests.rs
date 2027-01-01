use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use afterglow_core::matcher::{
    match_track, normalize_isrc, score_confidence, search_local_library, LyricsSearchQuery,
    TrackIdentity,
};
use afterglow_core::models::{LyricDocument, LyricTiming};
use afterglow_core::normalizer::{
    artist_variants, clean_album, clean_title, compact_key, normalize, phonetic_compact_key,
    phonetic_key, primary_artist, query_variants, strip_leading_artist, strip_subtitle,
    version_mismatch_penalty,
};
use afterglow_core::parsers::{parse_lrc, parse_plain, ParseMetadata};
use afterglow_core::sidecar::{
    find_sidecar_path, load_sidecar_document, read_lyrics_folder, title_and_artist_from_basename,
};
use uuid::Uuid;

fn make_doc(
    title: &str,
    artist: &str,
    source: &str,
    timing: LyricTiming,
    album: Option<&str>,
    duration: Option<f64>,
    track_identifier: Option<&str>,
    isrc: Option<&str>,
) -> LyricDocument {
    LyricDocument {
        id: Uuid::new_v4(),
        title: title.to_string(),
        artist: artist.to_string(),
        source_name: source.to_string(),
        lines: Vec::new(),
        timing,
        album: album.map(str::to_string),
        duration,
        track_identifier: track_identifier.map(str::to_string),
        isrc: isrc.map(str::to_string),
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("afterglow_s4_{tag}_{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn unicode_normalizer_preserves_scripts_and_penalizes_wrong_versions() {
    // Direct ports of Tests/TestMain.swift assertions
    assert_eq!(normalize("केसरिया"), "केसरिया");
    assert!(normalize("Hype Boy (하입보이)").contains("하입보이"));
    assert_eq!(
        normalize("పొలంగట్టు దుమ్ములోన ప్రేమ క్షమ స్త్రీ సామజవరగమన"),
        "పొలంగట్టు దుమ్ములోన ప్రేమ క్షమ స్త్రీ సామజవరగమన"
    );
    assert_eq!(
        LyricDocument::identity_key("Björk", "Army of Me!"),
        LyricDocument::identity_key("Bjork", "Army of Me")
    );
    assert!(LyricDocument::identity_key("రాహుల్", "నాటు నాటు").contains("నాటు నాటు"));

    assert_eq!(
        strip_leading_artist("Coldplay - Yellow", "Coldplay"),
        "Yellow"
    );
    assert_eq!(
        clean_title("Smells Like Teen Spirit (Remastered 2011)"),
        "Smells Like Teen Spirit"
    );
    assert_eq!(strip_subtitle("Hype Boy (하입보이)"), "Hype Boy");
    assert_eq!(
        clean_album("Ala Vaikunthapurramuloo (Original Motion Picture Soundtrack)"),
        "Ala Vaikunthapurramuloo"
    );
    assert_eq!(
        primary_artist("Artist One, Artist Two feat. Guest"),
        "Artist One"
    );
    let variants = artist_variants("S. S. Thaman, Sri Krishna");
    assert!(variants.iter().any(|v| v == "S. S. Thaman"));
    assert!(variants.iter().any(|v| v == "SS Thaman"));

    assert!(version_mismatch_penalty("Yellow", "Yellow (Karaoke Version)", "", None) < -0.25);
    assert!(version_mismatch_penalty("Yellow", "Yellow (Live)", "", None) < -0.10);
    assert_eq!(
        version_mismatch_penalty("Yellow (Live)", "Yellow (Live)", "", None),
        0.0
    );
    assert!(
        version_mismatch_penalty("Butta Bomma", "Butta Bomma Hindi", "", Some("Telugu")) < -0.35
    );
    assert_eq!(normalize("   ---  "), "");
}

#[test]
fn track_matching_handles_exact_fallback_ambiguity_duplicates_and_isrc() {
    let meta = ParseMetadata::new("Sample Track", "Local Artist", "exact.lrc");
    let exact = parse_lrc("[00:01.00]matched", &meta);
    let title_only = parse_plain(
        "fallback",
        &ParseMetadata::new("Sample Track", "", "title-only.txt"),
    );

    let track = TrackIdentity {
        title: "Sample Track".into(),
        artist: "Local Artist".into(),
        album: "Fixture".into(),
        duration: 20.0,
        track_identifier: None,
        isrc: None,
    };
    assert_eq!(
        match_track(&track, &[title_only.clone(), exact.clone()]).map(|d| d.source_name.as_str()),
        Some("exact.lrc")
    );
    assert_eq!(
        match_track(&track, &[title_only.clone()]).map(|d| d.source_name.as_str()),
        Some("title-only.txt")
    );
    let other = TrackIdentity {
        title: "Other".into(),
        ..track.clone()
    };
    assert!(match_track(&other, &[title_only, exact]).is_none());

    // Title-only local lyric declines artist ambiguity
    let sig_track = TrackIdentity {
        title: "Signal".into(),
        artist: "Artist Two".into(),
        album: "Fixture".into(),
        duration: 20.0,
        ..TrackIdentity::default()
    };
    let sig_title_only = make_doc(
        "Signal",
        "",
        "Signal.lrc",
        LyricTiming::Line,
        None,
        None,
        None,
        None,
    );
    let sig_other_artist = make_doc(
        "Signal",
        "Artist One",
        "Artist One - Signal.lrc",
        LyricTiming::Line,
        None,
        None,
        None,
        None,
    );
    assert_eq!(
        match_track(&sig_track, &[sig_title_only.clone()]).map(|d| d.source_name.as_str()),
        Some("Signal.lrc")
    );
    assert!(match_track(&sig_track, &[sig_title_only, sig_other_artist]).is_none());

    // Duplicate recordings tie-break by album, duration, and track identifier
    let album_ver = make_doc(
        "Signal",
        "Artist",
        "album.lrc",
        LyricTiming::Line,
        Some("Studio"),
        Some(200.0),
        Some("track-studio"),
        None,
    );
    let live_ver = make_doc(
        "Signal",
        "Artist",
        "live.lrc",
        LyricTiming::Line,
        Some("Live"),
        Some(260.0),
        Some("track-live"),
        None,
    );
    let studio_track = TrackIdentity {
        title: "Signal".into(),
        artist: "Artist".into(),
        album: "Studio".into(),
        duration: 201.0,
        ..TrackIdentity::default()
    };
    assert_eq!(
        match_track(&studio_track, &[live_ver.clone(), album_ver.clone()])
            .map(|d| d.source_name.as_str()),
        Some("album.lrc")
    );
    let identified = TrackIdentity {
        title: "Signal".into(),
        artist: "Artist".into(),
        album: "Live".into(),
        duration: 260.0,
        track_identifier: Some("track-live".into()),
        isrc: None,
    };
    assert_eq!(
        match_track(&identified, &[album_ver, live_ver]).map(|d| d.source_name.as_str()),
        Some("live.lrc")
    );

    // ISRC wins and rejects conflicting / duplicate identifiers
    let isrc_first = make_doc(
        "Signal",
        "Artist",
        "first.lrc",
        LyricTiming::Line,
        None,
        None,
        None,
        Some("US-ABC-26-00001"),
    );
    let isrc_second = make_doc(
        "Signal",
        "Artist",
        "second.lrc",
        LyricTiming::Line,
        None,
        None,
        None,
        Some("US-ABC-26-00002"),
    );
    let isrc_track = TrackIdentity {
        title: "Signal".into(),
        artist: "Artist".into(),
        isrc: Some("usabc2600002".into()),
        ..TrackIdentity::default()
    };
    assert_eq!(
        match_track(&isrc_track, &[isrc_first.clone(), isrc_second.clone()])
            .map(|d| d.source_name.as_str()),
        Some("second.lrc")
    );
    let q_isrc = LyricsSearchQuery {
        title: "Signal".into(),
        artist: "Artist".into(),
        isrc: Some("usabc2600002".into()),
        ..LyricsSearchQuery::default()
    };
    let isrc_results = search_local_library(&q_isrc, &[isrc_first, isrc_second]);
    assert_eq!(
        isrc_results
            .iter()
            .map(|r| r.document.source_name.as_str())
            .collect::<Vec<_>>(),
        vec!["second.lrc"]
    );
    assert_eq!(
        normalize_isrc(Some("us-abc-26-00002")),
        Some("USABC2600002".into())
    );
    assert_eq!(normalize_isrc(Some("---")), None);
}

#[test]
fn local_search_and_confidence_scorer_match_telugu_and_reject_dubs() {
    let search_exact = make_doc(
        "Signal",
        "Artist Two",
        "exact.lrc",
        LyricTiming::Line,
        Some("Signal EP"),
        Some(220.0),
        None,
        None,
    );
    let search_wrong = make_doc(
        "Signal",
        "Artist One",
        "other.txt",
        LyricTiming::Plain,
        None,
        None,
        None,
        None,
    );
    let results = search_local_library(
        &LyricsSearchQuery {
            title: "Signal".into(),
            artist: "Artist Two".into(),
            album: "Signal EP".into(),
            duration: Some(221.0),
            isrc: None,
        },
        &[search_wrong, search_exact],
    );
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].document.source_name, "exact.lrc");
    assert_eq!(results[0].provider_name, "Local library");
    assert!(results[0].confidence > results[1].confidence);
    assert!(results[0].has_synchronized_lyrics());
    assert!(!results[1].has_synchronized_lyrics());

    // Confidence scorer ISRC exact match & artist mismatch penalty
    let q = LyricsSearchQuery {
        title: "Signal".into(),
        artist: "Artist A".into(),
        album: "EP".into(),
        duration: Some(180.0),
        isrc: Some("US-XYZ-26-00001".into()),
    };
    let isrc_doc = make_doc(
        "Signal",
        "Artist A",
        "x",
        LyricTiming::Word,
        None,
        None,
        None,
        Some("usxyz2600001"),
    );
    let b = score_confidence(&q, &isrc_doc, None);
    assert!(b.isrc_match && (b.total - 1.0).abs() < 1e-9);

    let bad_doc = make_doc(
        "Signal",
        "Unrelated Band",
        "y",
        LyricTiming::Line,
        None,
        Some(180.0),
        None,
        None,
    );
    assert!(
        score_confidence(
            &LyricsSearchQuery {
                title: "Signal".into(),
                artist: "Artist A".into(),
                duration: Some(180.0),
                ..LyricsSearchQuery::default()
            },
            &bad_doc,
            None,
        )
        .total
            < 0.56
    );

    // Original Telugu regression cases from Tests/TestMain.swift
    let butta_q = LyricsSearchQuery {
        title: "Butta Bomma".into(),
        artist: "Armaan Malik".into(),
        album: "Ala Vaikunthapurramuloo".into(),
        duration: Some(199.0),
        isrc: None,
    };
    let butta_good = make_doc(
        "ButtaBomma",
        "Armaan Malik",
        "lrclib",
        LyricTiming::Line,
        None,
        Some(199.0),
        None,
        None,
    );
    let butta_bad_hindi = make_doc(
        "Buttabomma Hindi",
        "Shubham Rangra",
        "lrclib",
        LyricTiming::Line,
        None,
        Some(193.0),
        None,
        None,
    );
    assert!(score_confidence(&butta_q, &butta_good, Some("Telugu")).total >= 0.80);
    assert!(score_confidence(&butta_q, &butta_bad_hindi, Some("Telugu")).total < 0.35);

    let kurchi_q = LyricsSearchQuery {
        title: "Kurchi Madathapetti (From \"Guntur Kaaram\")".into(),
        artist: "S. S. Thaman, Sri Krishna".into(),
        duration: Some(217.0),
        ..LyricsSearchQuery::default()
    };
    let kurchi_hit = make_doc(
        "kurchi madathapetti",
        "thaman s",
        "lrclib",
        LyricTiming::Word,
        None,
        Some(216.0),
        None,
        None,
    );
    assert!(score_confidence(&kurchi_q, &kurchi_hit, Some("Telugu")).total >= 0.78);

    let naari_q = LyricsSearchQuery {
        title: "Naari Naari".into(),
        artist: "S. S. Thaman, Divya".into(),
        duration: Some(267.0),
        ..LyricsSearchQuery::default()
    };
    let wrong_hindi = make_doc(
        "The Naari Naari Song",
        "Sachin-Jigar",
        "lrclib",
        LyricTiming::Line,
        None,
        Some(197.0),
        None,
        None,
    );
    let wrong_persian = make_doc(
        "Nari Nari",
        "Alireza Roozegar",
        "lrclib",
        LyricTiming::Line,
        None,
        Some(185.0),
        None,
        None,
    );
    assert!(score_confidence(&naari_q, &wrong_hindi, Some("Telugu")).total < 0.40);
    assert!(score_confidence(&naari_q, &wrong_persian, Some("Telugu")).total < 0.40);
}

#[test]
fn subsystem3_integration_with_real_normalizer() {
    assert_eq!(compact_key("Butta Bomma"), "buttabomma");
    assert_eq!(compact_key("నాటు నాటు"), "naatunaatu");
    assert_eq!(phonetic_key("Seethakaalam"), phonetic_key("Sithakalam"));
    assert_eq!(
        phonetic_compact_key("Chuttamalle"),
        phonetic_compact_key("Chutamale")
    );

    let vars = query_variants(
        "నాటు నాటు",
        "Rahul Sipligunj",
        "RRR (Original Motion Picture Soundtrack)",
        Some("Telugu"),
    );
    assert!(vars.iter().any(|v| v.kind == "Original Telugu title"));
    assert!(vars.iter().any(|v| v.kind.contains("Transliterated")));
    assert_eq!(
        vars.iter()
            .map(|v| v.dedupe_key())
            .collect::<HashSet<_>>()
            .len(),
        vars.len()
    );
    assert!(vars.len() <= 10);

    let butta_vars = query_variants(
        "Butta Bomma",
        "Armaan Malik",
        "Ala Vaikunthapurramuloo",
        Some("Telugu"),
    );
    assert!(butta_vars.iter().any(|v| v
        .q
        .as_deref()
        .is_some_and(|q| q.eq_ignore_ascii_case("buttabomma"))));
}

#[test]
fn read_lyrics_folder_reads_repo_fixtures_and_enforces_priority_and_filters() {
    let fixture_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Tests/Fixtures/Lyrics");
    let docs = read_lyrics_folder(&fixture_dir);
    assert_eq!(docs.len(), 2);
    assert!(docs.iter().any(|d| d.title == "Sample Track"
        && d.artist == "Local Artist"
        && d.timing == LyricTiming::Line));
    assert!(docs.iter().any(|d| d.title == "Plain Song"
        && d.artist == "Local Artist"
        && d.timing == LyricTiming::Plain));

    assert_eq!(
        title_and_artist_from_basename("Local Artist - Sample Track"),
        ("Local Artist".into(), "Sample Track".into())
    );
    assert_eq!(
        title_and_artist_from_basename("Solo Title"),
        ("".into(), "Solo Title".into())
    );

    // Temp folder tests: timed beats plain, hidden skipped, empty skipped, Unicode filename, deterministic sort
    let tmp = temp_dir("folder");
    let sub = tmp.join("sub");
    fs::create_dir_all(&sub).unwrap();
    fs::write(tmp.join("Artist - Track.txt"), "plain line one\n").unwrap();
    fs::write(sub.join("Artist - Track.lrc"), "[00:01.00]timed line\n").unwrap();
    fs::write(tmp.join(".hidden.lrc"), "[00:01.00]should skip\n").unwrap();
    fs::write(tmp.join("empty.lrc"), "").unwrap();
    fs::write(tmp.join("ignored.md"), "not lyrics").unwrap();
    fs::write(tmp.join("రాహుల్ - నాటు నాటు.lrc"), "[00:02.00]నాటు నాటు\n").unwrap();
    fs::write(
        tmp.join("B - Beta.srt"),
        "1\n00:00:01,000 --> 00:00:02,000\nBeta cue\n",
    )
    .unwrap();
    fs::write(
        tmp.join("A - Alpha.vtt"),
        "WEBVTT\n\n00:01.000 --> 00:02.000\nAlpha cue\n",
    )
    .unwrap();
    fs::write(
        tmp.join("C - Gamma.ttml"),
        "<tt><body><p begin=\"1s\" end=\"2s\">Gamma</p></body></tt>",
    )
    .unwrap();

    let scanned = read_lyrics_folder(&tmp);
    let _ = fs::remove_dir_all(&tmp);

    assert_eq!(scanned.len(), 5);
    assert_eq!(
        scanned
            .iter()
            .find(|d| d.title == "Track")
            .map(|d| d.timing),
        Some(LyricTiming::Line)
    );
    assert!(scanned.iter().any(|d| d.title == "నాటు నాటు"));
    assert!(scanned.iter().all(|d| d.source_name != ".hidden.lrc"));
    assert!(scanned.iter().all(|d| d.source_name != "ignored.md"));
    assert!(scanned.iter().all(|d| d.source_name != "empty.lrc"));
    // Deterministic ascending lowercase title order
    let titles: Vec<String> = scanned.iter().map(|d| d.title.to_lowercase()).collect();
    let mut sorted = titles.clone();
    sorted.sort();
    assert_eq!(titles, sorted);
}

#[test]
fn sidecar_lyrics_finder_respects_priority_unicode_and_invalid_files() {
    let tmp = temp_dir("sidecar");
    let audio = tmp.join("TestSong.m4a");
    fs::write(&audio, b"").unwrap();
    fs::write(tmp.join("TestSong.txt"), "plain fallback").unwrap();
    fs::write(
        tmp.join("TestSong.lrc"),
        "[00:01.00]sidecar line one\n[00:04.00]sidecar line two",
    )
    .unwrap();

    let track = TrackIdentity {
        title: "TestSong".into(),
        artist: "Artist".into(),
        duration: 120.0,
        ..TrackIdentity::default()
    };
    let found_path = find_sidecar_path(&audio).expect("find lrc over txt");
    assert_eq!(found_path.extension().and_then(|e| e.to_str()), Some("lrc"));
    let doc = load_sidecar_document(&audio, &track).expect("load sidecar doc");
    assert_eq!(doc.timing, LyricTiming::Line);
    assert_eq!(doc.lines.len(), 2);
    assert_eq!(doc.source_name, "Sidecar · TestSong.lrc");

    // Empty/whitespace sidecar yields None
    let empty_audio = tmp.join("Empty.m4a");
    fs::write(&empty_audio, b"").unwrap();
    fs::write(tmp.join("Empty.lrc"), "   \n  ").unwrap();
    assert!(load_sidecar_document(&empty_audio, &track).is_none());

    // Missing sidecar yields None
    assert!(find_sidecar_path(&tmp.join("Missing.m4a")).is_none());

    // Unicode filename + ttml priority over srt/vtt/txt
    let uni_audio = tmp.join("నాటు నాటు.flac");
    fs::write(&uni_audio, b"").unwrap();
    fs::write(
        tmp.join("నాటు నాటు.ttml"),
        "<tt><body><p begin=\"1s\" end=\"3s\">ప్రేమ</p></body></tt>",
    )
    .unwrap();
    fs::write(tmp.join("నాటు నాటు.txt"), "plain").unwrap();
    let uni_doc = load_sidecar_document(&uni_audio, &track).expect("load unicode ttml sidecar");
    assert_eq!(uni_doc.source_name, "Sidecar · నాటు నాటు.ttml");
    assert_eq!(uni_doc.lines[0].text, "ప్రేమ");

    let _ = fs::remove_dir_all(&tmp);
}
