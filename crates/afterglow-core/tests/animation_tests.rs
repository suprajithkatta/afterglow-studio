use afterglow_core::animation::{
    AnimationMath, MotionEasing, MotionPhaseTimeline, MusicAwareDirector, MusicStructureAnalyzer,
    MusicalSection, Point2D, PresetTransition, PreviewLyricsEngine, RenderChoreography,
    SpringWordIconState,
};
use afterglow_core::models::{AnimationPresetID, LyricDocument, LyricTiming};
use afterglow_core::parsers::{parse_lrc, ParseMetadata};
use afterglow_core::playback_clock::PlaybackClock;
use uuid::Uuid;

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn lrc(source: &str, title: &str) -> LyricDocument {
    parse_lrc(source, &ParseMetadata::new(title, "Artist", "test.lrc"))
}

#[test]
fn easing_functions_and_animation_math_match_swift_boundaries() {
    // Clamping & smoothstep boundaries
    assert_eq!(AnimationMath::clamp(-5.0, 0.0, 1.0), 0.0);
    assert_eq!(AnimationMath::clamp(5.0, 0.0, 1.0), 1.0);
    assert_eq!(AnimationMath::smoothstep(-1.0), 0.0);
    assert_eq!(AnimationMath::smoothstep(0.5), 0.5);
    assert_eq!(AnimationMath::smoothstep(2.0), 1.0);
    assert!(approx(AnimationMath::ease_out_cubic(1.0), 1.0));
    assert!(approx(AnimationMath::ease_out_quad(0.5), 0.75));

    // Negative ages & NaN return 0 for kicks / springs
    assert_eq!(AnimationMath::landing_kick(-0.1), 0.0);
    assert_eq!(AnimationMath::landing_kick(f64::NAN), 0.0);
    assert_eq!(AnimationMath::constellation_kick(-1.0), 0.0);
    assert!(approx(AnimationMath::landing_kick(0.0), -1.0));
    assert!(AnimationMath::landing_kick(100.0).abs() < 1e-9);

    // Deterministic hashing & seeded PRNG
    assert_eq!(
        AnimationMath::stable_seed("Afterglow"),
        AnimationMath::stable_seed("Afterglow")
    );
    let s1 = AnimationMath::seeded(4, 9);
    assert!((0.0..1.0).contains(&s1));
    assert_eq!(s1, AnimationMath::seeded(4, 9));

    // Luminance check
    assert!(AnimationMath::should_use_dark_foreground(1.0, 1.0, 1.0));
    assert!(!AnimationMath::should_use_dark_foreground(0.1, 0.1, 0.1));

    // Geometry helpers
    let line = [Point2D { x: 0.0, y: 0.0 }, Point2D { x: 10.0, y: 20.0 }];
    let mid = AnimationMath::point_on_polyline(&line, 0.5);
    assert!(approx(mid.x, 5.0) && approx(mid.y, 10.0));
    assert!(AnimationMath::segments_cross(
        Point2D { x: 0.0, y: 0.0 },
        Point2D { x: 10.0, y: 10.0 },
        Point2D { x: 0.0, y: 10.0 },
        Point2D { x: 10.0, y: 0.0 }
    ));

    // MotionEasing curves & special expo snap thresholds
    assert_eq!(MotionEasing::ease_out_expo(0.999), 1.0);
    assert_eq!(MotionEasing::ease_in_expo(0.001), 0.0);
    assert_eq!(MotionEasing::ease_in_out_cubic(0.0), 0.0);
    assert!(approx(MotionEasing::ease_in_out_cubic(0.5), 0.5));
    assert_eq!(MotionEasing::ease_in_out_cubic(1.0), 1.0);
    assert!(approx(MotionEasing::ease_in_out_quart(0.5), 0.5));
    assert_eq!(MotionEasing::ease_out_circ(0.0), 0.0);
    assert_eq!(MotionEasing::ease_out_circ(1.0), 1.0);
    assert!(MotionEasing::ease_out_back(0.8, 1.56) > 1.0);
    assert!(MotionEasing::ease_in_back(0.3, 1.35) < 0.0);
    assert!(MotionEasing::anticipate_and_launch(0.09, 0.18, 0.09) < 0.0);
    assert_eq!(MotionEasing::anticipate_and_launch(1.0, 0.18, 0.09), 1.0);
    assert_eq!(MotionEasing::spring_settle(0.0, 18.0, 0.16), 0.0);
    assert!(approx(MotionEasing::spring_settle(100.0, 18.0, 0.16), 1.0));
    assert_eq!(MotionEasing::damped_impact(-0.5, 0.14, 42.0), 0.0);

    // SpringWordIconState
    let icon0 = SpringWordIconState::evaluate(-1.0);
    assert_eq!(icon0.scale, 0.2);
    assert_eq!(icon0.opacity, 0.0);
    assert_eq!(icon0.rotation_degrees, -14.0);
    let icon_settled = SpringWordIconState::evaluate(10.0);
    assert!(approx(icon_settled.scale, 1.0));
    assert_eq!(icon_settled.opacity, 1.0);
}

#[test]
fn preview_lyrics_loop_choreography_and_playback_clock_integration() {
    let doc = PreviewLyricsEngine::sample_document();
    assert_eq!(doc.timing, LyricTiming::Word);
    assert_eq!(doc.lines.len(), 8);
    assert_eq!(PreviewLyricsEngine::looped_position(36.0), 0.0);
    assert!(approx(PreviewLyricsEngine::looped_position(-1.5), 34.5));
    assert!(approx(PreviewLyricsEngine::looped_position(74.0), 2.0));

    let render_lines = RenderChoreography::build_lines(&doc);
    assert_eq!(render_lines.len(), 8);
    assert!(render_lines[0].is_word_synced);

    // Drive active moment read-only from accepted PlaybackClock
    let mut clock = PlaybackClock::new();
    clock.reset(Some("preview".into()), 0.0, 36.0, true, 100.0);
    let m0 =
        RenderChoreography::active_moment_for_clock(&clock, &render_lines, false, 101.0, 0.0, 0.0)
            .expect("active moment at 1.0s");
    assert_eq!(m0.index, 0);
    assert_eq!(m0.fade_out, 0.0);

    // Pause freezes moment progression across elapsed uptime
    clock.sync(1.0, 36.0, false, 101.0, "preview");
    let m_paused =
        RenderChoreography::active_moment_for_clock(&clock, &render_lines, false, 120.0, 0.0, 0.0)
            .expect("active moment while paused");
    assert_eq!(m_paused.index, 0);
    assert_eq!(m_paused.fade_out, 0.0);

    // Plain document returns line 0 and no active moment
    let plain_doc = LyricDocument {
        id: Uuid::new_v4(),
        title: "Plain".into(),
        artist: "A".into(),
        source_name: "p".into(),
        lines: vec![doc.lines[0].clone()],
        timing: LyricTiming::Plain,
        album: None,
        duration: None,
        track_identifier: None,
        isrc: None,
    };
    let plain_lines = RenderChoreography::build_lines(&plain_doc);
    assert!(!plain_lines[0].is_word_synced);
    assert_eq!(
        RenderChoreography::current_line_index(&plain_lines, 99.0, true),
        Some(0)
    );
    assert!(RenderChoreography::active_moment(&plain_lines, 1.0, true).is_none());
}

#[test]
fn preset_transition_and_motion_phase_timeline_match_swift_testmain() {
    // Ports Tests/TestMain.swift:364-392
    let doc = lrc(
        "[00:02.00]<00:02.00>one <00:02.50>two <00:03.00>three\n[00:05.00]next line",
        "P",
    );
    let render_lines = RenderChoreography::build_lines(&doc);
    let line = &render_lines[0];

    let entry = PresetTransition::line_entry_progress(
        Some(line),
        2.05,
        AnimationPresetID::WordSlam,
        1.0,
        false,
    );
    let exit_early = PresetTransition::line_exit_progress(
        Some(line),
        2.05,
        AnimationPresetID::WordSlam,
        1.0,
        false,
    );
    assert!((0.0..0.5).contains(&entry));
    assert_eq!(exit_early, 0.0);

    let exit_late = PresetTransition::line_exit_progress(
        Some(line),
        4.95,
        AnimationPresetID::WordSlam,
        1.0,
        false,
    );
    assert!(exit_late > 0.5 && exit_late <= 1.0);

    // Plain fallback
    assert_eq!(
        PresetTransition::line_entry_progress(
            Some(line),
            2.05,
            AnimationPresetID::WordSlam,
            1.0,
            true
        ),
        1.0
    );
    assert_eq!(
        PresetTransition::line_exit_progress(
            Some(line),
            4.95,
            AnimationPresetID::WordSlam,
            1.0,
            true
        ),
        0.0
    );

    // MotionPhaseTimeline lifecycle
    let ph = MotionPhaseTimeline {
        position: 3.5,
        line_start: 2.0,
        line_end: 5.0,
        enter_duration: 0.4,
        exit_duration: 0.4,
        is_plain: false,
    };
    assert!(approx(ph.raw_progress(), 0.5));
    assert_eq!(ph.enter_linear(), 1.0);
    assert_eq!(ph.exit_linear(), 0.0);
    assert_eq!(ph.presence_opacity(), 1.0);
    assert!(approx(ph.stagger_enter(0, 3, 0.55, 0.32), 1.0));
    assert_eq!(ph.stagger_exit(0, 3, 0.25), 0.0);
    assert!(approx(ph.word_age(&line.words[1]), 1.0));
    assert_eq!(ph.word_enter(&line.words[0], 0.34), 1.0);

    let eff = PresetTransition::effective_intensity(1.0, 0.9, true, 1.0);
    assert!((0.25..=1.9).contains(&eff));
}

#[test]
fn music_structure_analyzer_beat_pulse_and_director_match_swift() {
    // Repeated chorus detection (ports Tests/TestMain.swift:322-336)
    let repeated = lrc(
        "[00:01.00]opening line slowly fading\n[00:05.00]we run into the bright lights tonight\n[00:09.00]we run into the bright lights tonight\n[00:13.00]we run into the bright lights tonight\n[00:18.00]quiet bridge line standing alone\n[00:22.00]we run into the bright lights tonight\n[00:26.00]final echo drifting away now",
        "ChorusSong",
    );
    let analysis = MusicStructureAnalyzer::analyze(&repeated, None);
    assert!(analysis.has_confident_sections);
    assert_eq!(analysis.meta(1).section, MusicalSection::Chorus);
    assert!(analysis.meta(1).intensity > analysis.meta(0).intensity);

    // Conservative fallback on flat lyrics
    let flat = lrc(
        "[00:01.00]unique line one\n[00:05.00]unique line two\n[00:09.00]unique line three",
        "Flat",
    );
    let flat_analysis = MusicStructureAnalyzer::analyze(&flat, None);
    assert!(!flat_analysis.has_confident_sections);
    assert!(flat_analysis
        .lines
        .iter()
        .all(|m| m.section == MusicalSection::Unknown));
    assert_eq!(
        MusicAwareDirector::preset(
            MusicalSection::Unknown,
            0.5,
            AnimationPresetID::BlurReveal,
            1
        ),
        AnimationPresetID::BlurReveal
    );

    // Explicit section tags (ports Tests/TestMain.swift:354-363)
    let tagged = lrc(
        "[00:01.00][Intro] soft lights\n[00:05.00][Verse] walk home\n[00:09.00][Pre-Chorus] rising tide\n[00:13.00][Chorus] burn bright\n[00:17.00][Post-Chorus] oh oh\n[00:21.00][Bridge] quiet sky\n[00:25.00][Outro] fade out",
        "Tagged",
    );
    let tag_analysis = MusicStructureAnalyzer::analyze(&tagged, Some(120.0));
    assert!(tag_analysis.has_confident_sections);
    assert!(approx(tag_analysis.estimated_beat_interval, 0.5));
    assert!(tag_analysis.source_summary.contains("120 BPM"));
    let sections: Vec<MusicalSection> = tag_analysis.lines.iter().map(|m| m.section).collect();
    assert_eq!(
        sections,
        vec![
            MusicalSection::Intro,
            MusicalSection::Verse,
            MusicalSection::PreChorus,
            MusicalSection::Chorus,
            MusicalSection::PostChorus,
            MusicalSection::Bridge,
            MusicalSection::Outro,
        ]
    );
    assert!(tag_analysis.meta(3).intensity > tag_analysis.meta(1).intensity);

    // Beat pulse decays smoothly and zeroes when paused / invalid interval
    let p0 = MusicStructureAnalyzer::beat_pulse(0.0, 0.5, true);
    let p1 = MusicStructureAnalyzer::beat_pulse(0.25, 0.5, true);
    assert!(p0 > p1 && p1 > 0.0);
    assert_eq!(MusicStructureAnalyzer::beat_pulse(0.0, 0.5, false), 0.0);
    assert_eq!(MusicStructureAnalyzer::beat_pulse(0.0, 0.05, true), 0.0);

    // Slow vs fast tempo estimation
    let slow = lrc(
        "[00:00.00]hold still\n[00:07.50]breathe slow\n[00:15.00]stay warm",
        "Slow",
    );
    let fast = lrc(
        "[00:00.00]<00:00.00>run <00:00.22>fast <00:00.44>dont <00:00.66>stop <00:00.88>now\n[00:01.20]<00:01.20>keep <00:01.44>moving <00:01.68>through <00:01.92>night",
        "Fast",
    );
    assert!(
        MusicStructureAnalyzer::analyze(&fast, None).estimated_beat_interval
            < MusicStructureAnalyzer::analyze(&slow, None).estimated_beat_interval
    );

    // Track seed selects deterministic presets across sections
    assert_eq!(
        MusicAwareDirector::preset(MusicalSection::Outro, 0.4, AnimationPresetID::WordSlam, 9),
        AnimationPresetID::CinematicZoom
    );
    assert_eq!(
        MusicAwareDirector::preset(
            MusicalSection::PreChorus,
            0.8,
            AnimationPresetID::WordSlam,
            0
        ),
        AnimationPresetID::VerticalShutter
    );
    assert_eq!(
        MusicAwareDirector::preset(
            MusicalSection::PreChorus,
            0.6,
            AnimationPresetID::WordSlam,
            0
        ),
        AnimationPresetID::LetterSqueeze
    );
}

#[test]
fn shared_preview_clock_wraps_and_preserves_pause() {
    use afterglow_core::animation::PreviewClock;
    let mut clock = PreviewClock::default();
    assert_eq!(clock.snapshot(100.0), (false, 0.0));
    clock.set(true, 35.0, 10.0);
    assert_eq!(clock.snapshot(12.0), (true, 1.0));
    clock.set(false, 1.0, 12.0);
    assert_eq!(clock.snapshot(30.0), (false, 1.0));
    clock.set(true, 5.0, 30.0);
    assert_eq!(clock.snapshot(30.5), (true, 5.5));
}
