use std::collections::{HashMap, HashSet};

use afterglow_core::{
    AnimationEngineKind, AnimationPresetID, AppThemeID, ArtDirectionProfile,
    BackgroundAppearanceSettings, BackgroundMotionMode, BackgroundPosition, BackgroundSourceMode,
    CompositionMode, KineticFontWeightChoice, KineticTypographyPresetID, KineticTypographySettings,
    LyricDocument, LyricExperienceMode, LyricLine, LyricTiming, LyricWord, MotionCameraMode,
    MotionMaterialID, MotionSystemCategory, MotionSystemID, NotificationBackgroundStyle,
    NotificationFlowSettings, OverlayPlacement, PersistedState, PlayerChoice, PresetCategory,
    ResolvedSettings, RgbColor, StyleGroup, StyleID,
};
use serde_json::{json, Value};
use uuid::Uuid;

#[test]
fn enum_inventories_and_raw_values_match_swift() {
    assert_eq!(StyleID::ALL.len(), 19);
    let style_raws: HashSet<_> = StyleID::ALL.iter().map(|v| v.raw_value()).collect();
    assert_eq!(style_raws.len(), 19);
    let grouped_total: usize = StyleGroup::ALL
        .iter()
        .map(|g| StyleID::ALL.iter().filter(|s| s.group() == *g).count())
        .sum();
    assert_eq!(grouped_total, 19);
    assert_eq!(
        StyleID::ALL
            .iter()
            .filter(|s| s.group() == StyleGroup::Kinetic)
            .count(),
        8
    );
    assert_eq!(
        StyleID::ALL
            .iter()
            .filter(|s| s.group() == StyleGroup::Motion)
            .count(),
        5
    );
    assert_eq!(
        StyleID::ALL
            .iter()
            .filter(|s| s.group() == StyleGroup::Magnetic)
            .count(),
        2
    );
    assert_eq!(
        StyleID::ALL
            .iter()
            .filter(|s| s.group() == StyleGroup::Native)
            .count(),
        4
    );

    assert_eq!(AnimationEngineKind::ALL.len(), 8);
    let engine_names: HashSet<_> = AnimationEngineKind::ALL
        .iter()
        .map(|v| v.raw_value())
        .collect();
    assert_eq!(
        engine_names,
        HashSet::from([
            "Motion 30",
            "Presets",
            "Kinetic",
            "Flow",
            "Cinema",
            "Float",
            "Pulse",
            "Minimal"
        ])
    );

    assert_eq!(LyricExperienceMode::ALL.len(), 3);
    assert_eq!(
        LyricExperienceMode::ALL
            .iter()
            .map(|v| v.raw_value())
            .collect::<Vec<_>>(),
        vec!["Engines", "Kinetic Pro", "Notification Flow"]
    );

    assert_eq!(AnimationPresetID::ALL.len(), 22);
    assert_eq!(
        AnimationPresetID::ALL
            .iter()
            .map(|v| v.raw_value())
            .collect::<HashSet<_>>()
            .len(),
        22
    );
    assert_eq!(
        AnimationPresetID::ALL
            .iter()
            .filter(|p| p.category() == PresetCategory::Kinetic)
            .count(),
        6
    );
    assert_eq!(
        AnimationPresetID::ALL
            .iter()
            .filter(|p| p.category() == PresetCategory::Cinematic)
            .count(),
        5
    );
    assert_eq!(
        AnimationPresetID::ALL
            .iter()
            .filter(|p| p.category() == PresetCategory::Experimental)
            .count(),
        6
    );
    assert_eq!(
        AnimationPresetID::ALL
            .iter()
            .filter(|p| p.category() == PresetCategory::Musical)
            .count(),
        5
    );

    assert_eq!(MotionSystemID::ALL.len(), 30);
    assert_eq!(
        MotionSystemID::ALL
            .iter()
            .map(|v| v.raw_value())
            .collect::<HashSet<_>>()
            .len(),
        30
    );
    assert_eq!(MotionSystemCategory::ALL.len(), 6);
    for cat in MotionSystemCategory::ALL {
        assert_eq!(
            MotionSystemID::ALL
                .iter()
                .filter(|m| m.category() == *cat)
                .count(),
            5
        );
    }
    assert_eq!(
        MotionSystemID::ALL
            .iter()
            .filter(|m| m.uses_metal_shader())
            .count(),
        8
    );

    assert_eq!(KineticTypographyPresetID::ALL.len(), 20);
    assert_eq!(
        KineticTypographyPresetID::ALL
            .iter()
            .map(|v| v.raw_value())
            .collect::<HashSet<_>>()
            .len(),
        20
    );
    assert_eq!(KineticFontWeightChoice::ALL.len(), 6);
    assert_eq!(MotionMaterialID::ALL.len(), 10);
    assert_eq!(MotionCameraMode::ALL.len(), 7);
    assert_eq!(ArtDirectionProfile::ALL.len(), 9);
    assert_eq!(CompositionMode::ALL.len(), 5);
    assert_eq!(AppThemeID::ALL.len(), 6);
    assert!(!AppThemeID::WarmPaper.is_dark());
    assert!(!AppThemeID::Nordic.is_dark());
    assert!(AppThemeID::Midnight.is_dark());
    assert!(AppThemeID::Slate.is_dark());
    assert!(AppThemeID::Ember.is_dark());
    assert!(AppThemeID::Artwork.is_dark());

    assert_eq!(NotificationBackgroundStyle::ALL.len(), 3);
    assert_eq!(BackgroundSourceMode::ALL.len(), 2);
    assert_eq!(BackgroundMotionMode::ALL.len(), 2);
    assert_eq!(BackgroundPosition::ALL.len(), 3);
    assert_eq!(PlayerChoice::ALL.len(), 3);
    assert_eq!(OverlayPlacement::ALL.len(), 3);
}

#[test]
fn lyric_document_infers_legacy_timing_without_timing_field() {
    // Exact golden JSON from Tests/TestMain.swift line 125
    let legacy_line_json = r#"{"id":"00000000-0000-0000-0000-000000000001","title":"Legacy","artist":"Local","sourceName":"legacy.lrc","lines":[{"id":"00000000-0000-0000-0000-000000000002","start":1,"text":"line","words":[]}]}"#;
    let doc: LyricDocument = serde_json::from_str(legacy_line_json).unwrap();
    assert_eq!(doc.timing, LyricTiming::Line);
    assert_eq!(doc.lines.len(), 1);
    assert_eq!(
        doc.id,
        Uuid::parse_str("00000000-0000-0000-0000-000000000001").unwrap()
    );
    assert_eq!(doc.source_name, "legacy.lrc");
    assert!(doc.album.is_none());

    let legacy_word_json = r#"{
        "title": "WordLegacy",
        "artist": "Local",
        "sourceName": "word.lrc",
        "lines": [{
            "id": "00000000-0000-0000-0000-000000000010",
            "start": 2.0,
            "text": "hello world",
            "words": [
                {"id": "00000000-0000-0000-0000-000000000011", "text": "hello", "start": 2.0, "end": 2.5},
                {"id": "00000000-0000-0000-0000-000000000012", "text": "world", "start": 2.5}
            ]
        }]
    }"#;
    let word_doc: LyricDocument = serde_json::from_str(legacy_word_json).unwrap();
    assert_eq!(word_doc.timing, LyricTiming::Word);
    assert_eq!(word_doc.lines[0].words.len(), 2);
    assert!(word_doc.lines[0].words[1].end.is_none());
}

#[test]
fn lyric_document_line_at_handles_all_boundaries() {
    let empty = LyricDocument {
        id: Uuid::nil(),
        title: "Empty".into(),
        artist: "A".into(),
        source_name: "empty.lrc".into(),
        lines: vec![],
        timing: LyricTiming::Line,
        album: None,
        duration: None,
        track_identifier: None,
        isrc: None,
    };
    assert!(empty.line_at(0.0).is_none());
    assert!(empty.line_at(10.0).is_none());

    let doc = LyricDocument {
        id: Uuid::nil(),
        title: "Sample".into(),
        artist: "Local".into(),
        source_name: "sample.lrc".into(),
        lines: vec![
            LyricLine::new(3.0, "first line", vec![]),
            LyricLine::new(6.5, "second line", vec![]),
            LyricLine::new(12.0, "third line", vec![]),
        ],
        timing: LyricTiming::Line,
        album: None,
        duration: None,
        track_identifier: None,
        isrc: None,
    };

    assert!(doc.line_at(-1.0).is_none());
    assert!(doc.line_at(2.99).is_none());
    assert_eq!(
        doc.line_at(3.0).map(|(i, l)| (i, l.text.as_str())),
        Some((0, "first line"))
    );
    assert_eq!(
        doc.line_at(5.0).map(|(i, l)| (i, l.text.as_str())),
        Some((0, "first line"))
    );
    assert_eq!(
        doc.line_at(6.5).map(|(i, l)| (i, l.text.as_str())),
        Some((1, "second line"))
    );
    assert_eq!(
        doc.line_at(11.999).map(|(i, l)| (i, l.text.as_str())),
        Some((1, "second line"))
    );
    assert_eq!(
        doc.line_at(12.0).map(|(i, l)| (i, l.text.as_str())),
        Some((2, "third line"))
    );
    assert_eq!(
        doc.line_at(999.0).map(|(i, l)| (i, l.text.as_str())),
        Some((2, "third line"))
    );
}

#[test]
fn lyric_document_export_lrc_preserves_plain_line_and_word_formats() {
    let plain = LyricDocument {
        id: Uuid::nil(),
        title: "P".into(),
        artist: "A".into(),
        source_name: "p.txt".into(),
        lines: vec![
            LyricLine::new(0.0, "first plain", vec![]),
            LyricLine::new(0.0, "second plain", vec![]),
        ],
        timing: LyricTiming::Plain,
        album: None,
        duration: None,
        track_identifier: None,
        isrc: None,
    };
    assert_eq!(plain.export_lrc(), "first plain\nsecond plain");

    let line = LyricDocument {
        id: Uuid::nil(),
        title: "L".into(),
        artist: "A".into(),
        source_name: "l.lrc".into(),
        lines: vec![LyricLine::new(65.25, "chorus line", vec![])],
        timing: LyricTiming::Line,
        album: None,
        duration: None,
        track_identifier: None,
        isrc: None,
    };
    assert_eq!(line.export_lrc(), "[01:05.25]chorus line");

    let word = LyricDocument {
        id: Uuid::nil(),
        title: "W".into(),
        artist: "A".into(),
        source_name: "w.lrc".into(),
        lines: vec![LyricLine::new(
            10.0,
            "hello world",
            vec![
                LyricWord::new("hello", 10.0, Some(10.5)),
                LyricWord::new("world", 10.5, Some(11.2)),
            ],
        )],
        timing: LyricTiming::Word,
        album: None,
        duration: None,
        track_identifier: None,
        isrc: None,
    };
    assert_eq!(
        word.export_lrc(),
        "[00:10.00]<00:10.00>hello <00:10.50>world"
    );
}

#[test]
fn uuid_and_color_serialization_match_swift() {
    let id = Uuid::parse_str("a1b2c3d4-e5f6-4789-abcd-ef0123456789").unwrap();
    let doc = LyricDocument {
        id,
        title: "T".into(),
        artist: "A".into(),
        source_name: "s.lrc".into(),
        lines: vec![LyricLine {
            id: Uuid::parse_str("0f1e2d3c-4b5a-4698-8765-43210fedcba9").unwrap(),
            start: 1.0,
            text: "hi".into(),
            words: vec![],
        }],
        timing: LyricTiming::Line,
        album: None,
        duration: None,
        track_identifier: None,
        isrc: None,
    };
    let val: Value = serde_json::to_value(&doc).unwrap();
    assert_eq!(
        val["id"].as_str(),
        Some("A1B2C3D4-E5F6-4789-ABCD-EF0123456789")
    );
    assert_eq!(
        val["lines"][0]["id"].as_str(),
        Some("0F1E2D3C-4B5A-4698-8765-43210FEDCBA9")
    );
    assert_eq!(val["sourceName"].as_str(), Some("s.lrc"));
    assert!(val.get("album").is_none());
    assert!(val.get("trackIdentifier").is_none());

    // Lowercase UUID input parses cleanly and round-trips to uppercase.
    let lowercase = serde_json::to_string(&val).unwrap().to_lowercase();
    // Restore camelCase key names after lowercasing UUID values.
    let fixed_keys = lowercase.replace("sourcename", "sourceName");
    let parsed: LyricDocument = serde_json::from_str(&fixed_keys).unwrap();
    assert_eq!(parsed.id, id);

    // Color defaults match Swift `Int(component * 255)` truncation.
    assert_eq!(RgbColor::new(0.96, 0.95, 0.90).to_hex_string(), "F4F2E5");
    assert_eq!(RgbColor::new(0.73, 0.95, 0.42).to_hex_string(), "BAF26B");
    assert_eq!(RgbColor::new(0.60, 0.63, 0.67).to_hex_string(), "99A0AA");

    // Invalid hex falls back to 0xF5F2E6 (including `#`-prefixed strings, matching Swift).
    assert_eq!(RgbColor::from_hex("invalid").to_hex_string(), "F5F2E6");
    assert_eq!(RgbColor::from_hex("#BAF26B").to_hex_string(), "F5F2E6");
    assert_eq!(RgbColor::from_hex("baf26b").to_hex_string(), "BAF26B");
}

#[test]
fn persisted_state_round_trips_and_omits_secrets() {
    let mut offsets = HashMap::new();
    offsets.insert("artist|title".to_string(), -0.25);

    let settings = ResolvedSettings {
        selected_style: StyleID::Constellation,
        selected_engine: AnimationEngineKind::Studio,
        active_experience: LyricExperienceMode::KineticTypography,
        app_theme: AppThemeID::Midnight,
        selected_motion_system: MotionSystemID::LiquidChrome,
        selected_preset: AnimationPresetID::RadialBurst,
        overlay_opacity: 0.1, // should clamp to 0.2 on persist
        overlay_placement: OverlayPlacement::Top,
        display_ids: vec!["69733248".to_string()],
        pinned_styles: vec![StyleID::Ship, StyleID::Constellation],
        per_track_offsets: offsets,
        selected_identity: Some("artist|title".to_string()),
        lyric_folder_path: Some("C:\\Music\\Lyrics".to_string()),
        ..ResolvedSettings::default()
    };

    let persisted = settings.to_persisted();
    let json_val = serde_json::to_value(&persisted).unwrap();

    // Exact Swift camelCase keys including `displayIDs`.
    assert!(json_val.get("displayIDs").is_some());
    assert!(json_val.get("displayIds").is_none());
    assert_eq!(json_val["selectedStyle"], json!("Constellation"));
    assert_eq!(json_val["selectedEngine"], json!("Motion 30"));
    assert_eq!(json_val["activeExperience"], json!("Kinetic Pro"));
    assert_eq!(json_val["appTheme"], json!("Midnight"));
    assert_eq!(json_val["selectedMotionSystem"], json!("Liquid Chrome"));
    assert_eq!(json_val["selectedPreset"], json!("Radial Burst"));
    assert_eq!(json_val["overlayPlacement"], json!("Top"));
    assert_eq!(json_val["overlayOpacity"], json!(0.2));

    // Secret keys must never be emitted.
    assert!(json_val.get("musixmatchAPIKey").is_none());
    assert!(json_val.get("ciderAppToken").is_none());

    let encoded = serde_json::to_string(&persisted).unwrap();
    let decoded: PersistedState = serde_json::from_str(&encoded).unwrap();
    let restored = ResolvedSettings::from_persisted(decoded);
    assert_eq!(restored.selected_style, StyleID::Constellation);
    assert_eq!(restored.selected_engine, AnimationEngineKind::Studio);
    assert_eq!(
        restored.active_experience,
        LyricExperienceMode::KineticTypography
    );
    assert_eq!(restored.app_theme, AppThemeID::Midnight);
    assert_eq!(restored.overlay_opacity, 0.2);
    assert_eq!(restored.overlay_placement, OverlayPlacement::Top);
    assert_eq!(restored.display_ids, vec!["69733248"]);
    assert_eq!(
        restored.pinned_styles,
        vec![StyleID::Ship, StyleID::Constellation]
    );
}

#[test]
fn persisted_state_handles_legacy_minimal_json_nulls_and_drops_legacy_secrets() {
    // Minimal v1 legacy payload mirroring Swift's earliest PersistedState (no optional keys)
    // plus legacy plaintext secret keys that must be ignored and never re-serialized.
    let legacy_json = json!({
        "selectedStyle": "Ship",
        "selectedPlayer": "Automatic",
        "fontName": "SF Pro Rounded",
        "textScale": 1.0,
        "textColor": "F4F2E5",
        "accentColor": "BAF26B",
        "secondaryColor": "99A0AA",
        "matchArtwork": false,
        "overlayEnabled": false,
        "overlayOpacity": null,
        "backgroundBlur": null,
        "kineticTypography": null,
        "notificationFlow": null,
        "musixmatchAPIKey": "should-never-persist",
        "ciderAppToken": "should-never-persist",
        "keepAwake": false,
        "displayIDs": ["1"],
        "pinnedStyles": ["Ship", "UnknownLegacyStyle"],
        "perTrackOffsets": {}
    });

    let decoded: PersistedState = serde_json::from_value(legacy_json).unwrap();
    let resolved = ResolvedSettings::from_persisted(decoded);

    assert_eq!(resolved.selected_style, StyleID::Ship);
    assert_eq!(resolved.selected_engine, AnimationEngineKind::Kinetic);
    assert_eq!(resolved.active_experience, LyricExperienceMode::Standard);
    assert_eq!(resolved.app_theme, AppThemeID::WarmPaper);
    assert_eq!(
        resolved.selected_motion_system,
        MotionSystemID::Perspective3DTypography
    );
    assert_eq!(resolved.selected_preset, AnimationPresetID::WordSlam);
    assert_eq!(resolved.overlay_opacity, 1.0);
    assert_eq!(resolved.overlay_always_on_top, true);
    assert_eq!(resolved.overlay_placement, OverlayPlacement::Bottom);
    assert_eq!(resolved.background.blur, 0.0);
    assert_eq!(resolved.background.darkness, 0.38);
    assert_eq!(resolved.background.opacity, 1.0);
    assert_eq!(
        resolved.kinetic_typography,
        KineticTypographySettings::default()
    );
    assert_eq!(
        resolved.notification_flow,
        NotificationFlowSettings::default()
    );
    assert_eq!(resolved.pinned_styles, vec![StyleID::Ship]);
    assert!(resolved.lrclib_enabled);
    assert!(resolved.lyrics_ovh_enabled);
    assert!(!resolved.offline_only_mode);
    assert!(resolved.isrc_enrichment_enabled);
    assert!(resolved.auto_bluetooth_delay);

    let reserialized = serde_json::to_value(resolved.to_persisted()).unwrap();
    assert!(reserialized.get("musixmatchAPIKey").is_none());
    assert!(reserialized.get("ciderAppToken").is_none());
    assert!(!serde_json::to_string(&reserialized)
        .unwrap()
        .contains("should-never-persist"));
}

#[test]
fn settings_clamping_rules_match_swift() {
    let bg_default = BackgroundAppearanceSettings::default();
    assert!(bg_default.shows_actual_image());
    assert_eq!(bg_default.clamped_blur(), 0.0);
    assert_eq!(bg_default.clamped_opacity(), 1.0);
    assert_eq!(bg_default.clamped_darkness(), 0.38);

    let bg_extreme = BackgroundAppearanceSettings {
        source_mode: BackgroundSourceMode::OriginalImage,
        motion_mode: BackgroundMotionMode::StaticImage,
        position: BackgroundPosition::Top,
        blur: 99.0,
        darkness: 2.0,
        opacity: -0.5,
    };
    assert_eq!(bg_extreme.clamped_blur(), 40.0);
    assert_eq!(bg_extreme.clamped_darkness(), 0.90);
    assert_eq!(bg_extreme.clamped_opacity(), 0.05);

    let bg_theme = BackgroundAppearanceSettings {
        source_mode: BackgroundSourceMode::ThemeColors,
        ..BackgroundAppearanceSettings::default()
    };
    assert!(!bg_theme.shows_actual_image());

    let nf = NotificationFlowSettings {
        card_width_scale: 2.0,
        card_height_scale: 0.1,
        corner_radius: 99.0,
        card_spacing: 100.0,
        visible_cards: 4,
        glass_transparency: 0.01,
        background_blur: -5.0,
        border_intensity: 2.0,
        glow_intensity: -1.0,
        animation_speed: 5.0,
        typography_scale: 0.2,
        audio_reactivity: 9.0,
        ..NotificationFlowSettings::default()
    };
    assert_eq!(nf.clamped_width(), 0.94);
    assert_eq!(nf.clamped_height(), 0.70);
    assert_eq!(nf.clamped_radius(), 44.0);
    assert_eq!(nf.clamped_spacing(), 48.0);
    assert_eq!(nf.clamped_visible(), 3);
    assert_eq!(nf.clamped_transparency(), 0.06);
    assert_eq!(nf.clamped_blur(), 0.0);
    assert_eq!(nf.clamped_border(), 1.0);
    assert_eq!(nf.clamped_glow(), 0.0);
    assert_eq!(nf.clamped_speed(), 2.0);
    assert_eq!(nf.clamped_type(), 0.7);
    assert_eq!(nf.clamped_audio(), 2.0);

    let nf5 = NotificationFlowSettings {
        visible_cards: 6,
        ..NotificationFlowSettings::default()
    };
    assert_eq!(nf5.clamped_visible(), 5);

    let kt = KineticTypographySettings {
        animation_speed: 0.01,
        animation_duration: 9.0,
        blur_intensity: -1.0,
        glow_intensity: 5.0,
        audio_reactivity: -0.5,
        ..KineticTypographySettings::default()
    };
    assert_eq!(kt.clamped_speed(), 0.35);
    assert_eq!(kt.clamped_duration(), 1.4);
    assert_eq!(kt.clamped_blur(), 0.0);
    assert_eq!(kt.clamped_glow(), 2.0);
    assert_eq!(kt.clamped_audio(), 0.0);

    let extreme_persisted = PersistedState {
        motion_speed: Some(9.0),
        motion_depth: Some(0.01),
        motion_particle_density: Some(5.0),
        motion_complexity: Some(-1.0),
        preset_duration: Some(0.1),
        preset_intensity: Some(9.0),
        background_blur: Some(99.0),
        background_darkness: Some(2.0),
        background_opacity: Some(-0.5),
        overlay_opacity: Some(0.01),
        cinema_animation_speed: Some(9.0),
        ..ResolvedSettings::default().to_persisted()
    };
    let clamped = ResolvedSettings::from_persisted(extreme_persisted);
    assert_eq!(clamped.motion_speed, 2.0);
    assert_eq!(clamped.motion_depth, 0.2);
    assert_eq!(clamped.motion_particle_density, 2.0);
    assert_eq!(clamped.motion_complexity, 0.2);
    assert_eq!(clamped.preset_duration, 0.5);
    assert_eq!(clamped.preset_intensity, 1.8);
    assert_eq!(clamped.background.blur, 40.0);
    assert_eq!(clamped.background.darkness, 0.90);
    assert_eq!(clamped.background.opacity, 0.05);
    assert_eq!(clamped.overlay_opacity, 0.2);
    assert_eq!(clamped.cinema_animation_speed, 1.75);
}

#[test]
fn resolved_settings_deduplicates_display_ids_and_pinned_styles() {
    // Duplicates removed deterministically in first-seen order (Swift Set enforces uniqueness;
    // Swift Set itself does not guarantee iteration order).
    let dup_json = json!({
        "selectedStyle": "Ship",
        "selectedPlayer": "Automatic",
        "fontName": "SF Pro Rounded",
        "textScale": 1.0,
        "textColor": "F4F2E5",
        "accentColor": "BAF26B",
        "secondaryColor": "99A0AA",
        "matchArtwork": false,
        "overlayEnabled": false,
        "keepAwake": false,
        "displayIDs": ["2", "1", "2", "3", "1"],
        "pinnedStyles": ["Ship", "UnknownLegacyStyle", "Web", "Ship", "Web", "Constellation"],
        "perTrackOffsets": { "a|b": 0.5 }
    });
    let resolved = ResolvedSettings::from_persisted(serde_json::from_value(dup_json).unwrap());
    assert_eq!(resolved.display_ids, vec!["2", "1", "3"]);
    assert_eq!(
        resolved.pinned_styles,
        vec![StyleID::Ship, StyleID::Web, StyleID::Constellation]
    );
    // Unrelated fields preserved unchanged.
    assert_eq!(resolved.selected_style, StyleID::Ship);
    assert_eq!(resolved.font_name, "SF Pro Rounded");
    assert_eq!(resolved.per_track_offsets.get("a|b"), Some(&0.5));

    // Inputs with no duplicates remain unchanged.
    let unique_state = PersistedState {
        display_ids: vec!["10".to_string(), "20".to_string()],
        pinned_styles: vec!["Silk".to_string(), "Record".to_string()],
        ..ResolvedSettings::default().to_persisted()
    };
    let unique_resolved = ResolvedSettings::from_persisted(unique_state);
    assert_eq!(unique_resolved.display_ids, vec!["10", "20"]);
    assert_eq!(
        unique_resolved.pinned_styles,
        vec![StyleID::Silk, StyleID::Record]
    );

    // Empty collections remain empty.
    let empty_state = PersistedState {
        display_ids: vec![],
        pinned_styles: vec![],
        ..ResolvedSettings::default().to_persisted()
    };
    let empty_resolved = ResolvedSettings::from_persisted(empty_state);
    assert!(empty_resolved.display_ids.is_empty());
    assert!(empty_resolved.pinned_styles.is_empty());
}

#[test]
fn lyric_document_null_missing_and_explicit_uuid_behavior() {
    let null_id_json = r#"{
        "id": null,
        "title": "NullID",
        "artist": "Local",
        "sourceName": "null.lrc",
        "lines": [],
        "timing": "line"
    }"#;
    let first: LyricDocument = serde_json::from_str(null_id_json).unwrap();
    let second: LyricDocument = serde_json::from_str(null_id_json).unwrap();
    assert!(!first.id.is_nil());
    assert_eq!(first.id.get_version(), Some(uuid::Version::Random));
    assert!(!second.id.is_nil());
    assert_eq!(second.id.get_version(), Some(uuid::Version::Random));
    assert_ne!(first.id, second.id);

    let missing_id_json = r#"{
        "title": "MissingID",
        "artist": "Local",
        "sourceName": "missing.lrc",
        "lines": [],
        "timing": "line"
    }"#;
    let missing: LyricDocument = serde_json::from_str(missing_id_json).unwrap();
    assert!(!missing.id.is_nil());
    assert_eq!(missing.id.get_version(), Some(uuid::Version::Random));

    let explicit = Uuid::parse_str("12345678-9abc-4def-8123-456789abcdef").unwrap();
    let explicit_json = json!({
        "id": "12345678-9abc-4def-8123-456789abcdef",
        "title": "ExplicitID",
        "artist": "Local",
        "sourceName": "explicit.lrc",
        "lines": [],
        "timing": "line"
    });
    let preserved: LyricDocument = serde_json::from_value(explicit_json).unwrap();
    assert_eq!(preserved.id, explicit);
}

#[test]
fn kinetic_typography_settings_rejects_any_missing_required_field() {
    let base_parent = json!({
        "selectedStyle": "Ship",
        "selectedPlayer": "Automatic",
        "fontName": "SF Pro Rounded",
        "textScale": 1.0,
        "textColor": "F4F2E5",
        "accentColor": "BAF26B",
        "secondaryColor": "99A0AA",
        "matchArtwork": false,
        "overlayEnabled": false,
        "keepAwake": false,
        "displayIDs": [],
        "pinnedStyles": [],
        "perTrackOffsets": {},
        "kineticTypography": serde_json::to_value(KineticTypographySettings::default()).unwrap()
    });
    // Baseline must succeed.
    assert!(serde_json::from_value::<PersistedState>(base_parent.clone()).is_ok());

    let required_fields = [
        "activePreset",
        "fontFamily",
        "fontSizeScale",
        "fontWeight",
        "letterSpacing",
        "wordSpacing",
        "animationSpeed",
        "blurIntensity",
        "glowIntensity",
        "animationDuration",
        "backgroundOpacity",
        "wordHighlightEnabled",
        "audioReactivity",
    ];
    for field in required_fields {
        let mut parent = base_parent.clone();
        let nested = parent["kineticTypography"].as_object_mut().unwrap();
        assert!(nested.remove(field).is_some(), "expected field {field}");
        let err = serde_json::from_value::<PersistedState>(parent)
            .expect_err(&format!("missing {field} should fail deserialization"));
        assert!(
            err.to_string()
                .contains(&format!("missing field `{field}`")),
            "unexpected error for {field}: {err}"
        );
    }
}

#[test]
fn notification_flow_settings_rejects_any_missing_required_field() {
    let base_parent = json!({
        "selectedStyle": "Ship",
        "selectedPlayer": "Automatic",
        "fontName": "SF Pro Rounded",
        "textScale": 1.0,
        "textColor": "F4F2E5",
        "accentColor": "BAF26B",
        "secondaryColor": "99A0AA",
        "matchArtwork": false,
        "overlayEnabled": false,
        "keepAwake": false,
        "displayIDs": [],
        "pinnedStyles": [],
        "perTrackOffsets": {},
        "notificationFlow": serde_json::to_value(NotificationFlowSettings::default()).unwrap()
    });
    // Baseline must succeed.
    assert!(serde_json::from_value::<PersistedState>(base_parent.clone()).is_ok());

    let required_fields = [
        "cardWidthScale",
        "cardHeightScale",
        "cornerRadius",
        "cardSpacing",
        "visibleCards",
        "glassTransparency",
        "backgroundBlur",
        "borderIntensity",
        "glowIntensity",
        "animationSpeed",
        "typographyScale",
        "fontFamily",
        "backgroundStyle",
        "audioReactivity",
    ];
    for field in required_fields {
        let mut parent = base_parent.clone();
        let nested = parent["notificationFlow"].as_object_mut().unwrap();
        assert!(nested.remove(field).is_some(), "expected field {field}");
        let err = serde_json::from_value::<PersistedState>(parent)
            .expect_err(&format!("missing {field} should fail deserialization"));
        assert!(
            err.to_string()
                .contains(&format!("missing field `{field}`")),
            "unexpected error for {field}: {err}"
        );
    }
}
