use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::{AnimationPresetID, LyricDocument, LyricLine, LyricTiming, LyricWord};
use crate::normalizer;
use crate::playback_clock::PlaybackClock;

static EXPLICIT_SECTION_TAG_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^\s*[\[(]?\s*(intro|verse|pre[-\s]?chorus|post[-\s]?chorus|chorus|hook|refrain|bridge|outro)\b",
    )
    .expect("valid section tag regex")
});

/// 2D point used by portable geometry helpers (replaces `CGPoint` in core).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point2D {
    pub x: f64,
    pub y: f64,
}

/// Portable preview lyrics constants and loop helper (`AnimationEngine.swift:6-46`).
pub struct PreviewLyricsEngine;

impl PreviewLyricsEngine {
    pub const LOOP_DURATION: f64 = 36.0;
    pub const SAMPLE_ARTIST: &'static str = "Afterglow Studio";
    pub const SAMPLE_TITLE: &'static str = "Preview Reel";

    pub fn sample_document() -> LyricDocument {
        let phrases: &[(f64, f64, &[(&str, f64)])] = &[
            (
                0.0,
                3.8,
                &[
                    ("we", 0.0),
                    ("drew", 0.35),
                    ("the", 0.72),
                    ("stars", 0.95),
                    ("ourselves", 1.55),
                    ("out", 2.3),
                    ("of", 2.6),
                    ("nothing", 2.85),
                ],
            ),
            (
                3.9,
                8.2,
                &[
                    ("midnight", 3.9),
                    ("spills", 4.55),
                    ("across", 5.05),
                    ("the", 5.6),
                    ("glass", 5.85),
                    ("tonight", 6.55),
                ],
            ),
            (
                8.3,
                12.6,
                &[
                    ("i", 8.3),
                    ("keep", 8.65),
                    ("your", 9.05),
                    ("echo", 9.4),
                    ("folded", 10.05),
                    ("in", 10.65),
                    ("the", 10.9),
                    ("light", 11.15),
                ],
            ),
            (
                12.7,
                16.8,
                &[
                    ("every", 12.7),
                    ("lamp", 13.25),
                    ("along", 13.75),
                    ("the", 14.2),
                    ("harbor", 14.45),
                    ("fades", 15.1),
                    ("to", 15.65),
                    ("gold", 15.9),
                ],
            ),
            (
                16.9,
                21.2,
                &[
                    ("hold", 16.9),
                    ("the", 17.35),
                    ("frequency", 17.6),
                    ("until", 18.65),
                    ("we", 19.2),
                    ("drift", 19.55),
                    ("awake", 20.1),
                ],
            ),
            (
                21.3,
                25.8,
                &[
                    ("you", 21.3),
                    ("hear", 21.65),
                    ("the", 22.0),
                    ("city", 22.25),
                    ("breathing", 22.85),
                    ("slow", 23.65),
                    ("and", 24.15),
                    ("wide", 24.45),
                ],
            ),
            (
                25.9,
                30.6,
                &[
                    ("paper", 25.9),
                    ("lanterns", 26.45),
                    ("climbing", 27.15),
                    ("through", 27.85),
                    ("the", 28.3),
                    ("rain", 28.55),
                    ("again", 29.3),
                ],
            ),
            (
                30.7,
                35.6,
                &[
                    ("turn", 30.7),
                    ("the", 31.05),
                    ("dial", 31.3),
                    ("and", 31.85),
                    ("let", 32.15),
                    ("the", 32.45),
                    ("afterglow", 32.75),
                    ("remain", 33.85),
                ],
            ),
        ];

        let lines = phrases
            .iter()
            .map(|(start, end, items)| {
                let words: Vec<LyricWord> = items
                    .iter()
                    .enumerate()
                    .map(|(idx, (text, w_start))| {
                        let w_end = if idx + 1 < items.len() {
                            items[idx + 1].1
                        } else {
                            *end
                        };
                        LyricWord {
                            id: Uuid::new_v4(),
                            text: (*text).to_string(),
                            start: *w_start,
                            end: Some(w_end),
                        }
                    })
                    .collect();
                let text = items.iter().map(|(t, _)| *t).collect::<Vec<_>>().join(" ");
                LyricLine {
                    id: Uuid::new_v4(),
                    start: *start,
                    text,
                    words,
                }
            })
            .collect();

        LyricDocument {
            id: Uuid::new_v4(),
            title: Self::SAMPLE_TITLE.to_string(),
            artist: Self::SAMPLE_ARTIST.to_string(),
            source_name: "Sample preview".to_string(),
            lines,
            timing: LyricTiming::Word,
            album: Some("Built-in demo".to_string()),
            duration: Some(Self::LOOP_DURATION),
            track_identifier: None,
            isrc: None,
        }
    }

    pub fn looped_position(time: f64) -> f64 {
        let wrapped = time % Self::LOOP_DURATION;
        if wrapped < 0.0 {
            wrapped + Self::LOOP_DURATION
        } else {
            wrapped
        }
    }
}

/// Shared, monotonic sample preview clock. All window bootstraps observe the same position.
#[derive(Debug, Default, Clone, Copy)]
pub struct PreviewClock {
    playing: bool,
    anchor_position: f64,
    anchor_uptime: f64,
}

impl PreviewClock {
    pub fn set(&mut self, playing: bool, position_secs: f64, uptime_secs: f64) {
        self.playing = playing;
        self.anchor_position = if position_secs.is_finite() {
            PreviewLyricsEngine::looped_position(position_secs)
        } else {
            0.0
        };
        self.anchor_uptime = uptime_secs;
    }

    pub fn snapshot(&self, uptime_secs: f64) -> (bool, f64) {
        let elapsed = if self.playing {
            (uptime_secs - self.anchor_uptime).max(0.0)
        } else {
            0.0
        };
        (
            self.playing,
            PreviewLyricsEngine::looped_position(self.anchor_position + elapsed),
        )
    }
}

/// Mirrors Swift `RenderLine` (`AnimationEngine.swift:48-56`).
#[derive(Debug, Clone, PartialEq)]
pub struct RenderLine {
    pub index: usize,
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub words: Vec<LyricWord>,
    pub is_word_synced: bool,
    pub average_word_duration: f64,
}

/// Mirrors Swift `RenderMoment` (`AnimationEngine.swift:127-134`).
#[derive(Debug, Clone, PartialEq)]
pub struct RenderMoment {
    pub index: usize,
    pub line: RenderLine,
    pub start: f64,
    pub end: f64,
    pub fade_out: f64,
    pub average_length: f64,
}

/// Mirrors Swift `RenderChoreography` (`AnimationEngine.swift:136-187`).
pub struct RenderChoreography;

impl RenderChoreography {
    pub fn build_lines(document: &LyricDocument) -> Vec<RenderLine> {
        let count = document.lines.len();
        document
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let next_start = if index + 1 < count {
                    document.lines[index + 1].start
                } else {
                    line.start + 4.5
                };
                let fallback_end = if document.timing == LyricTiming::Plain {
                    line.start + 4.0
                } else {
                    next_start.min(line.start + 7.5).max(line.start + 0.8)
                };

                if document.timing == LyricTiming::Word && !line.words.is_empty() {
                    let normalized_words: Vec<LyricWord> = line
                        .words
                        .iter()
                        .enumerate()
                        .map(|(w_idx, word)| {
                            let default_end = if w_idx + 1 < line.words.len() {
                                line.words[w_idx + 1].start
                            } else {
                                fallback_end
                            };
                            let end = word.end.unwrap_or(default_end).max(word.start + 0.06);
                            LyricWord {
                                id: word.id,
                                text: word.text.clone(),
                                start: word.start,
                                end: Some(end),
                            }
                        })
                        .collect();
                    let start = normalized_words
                        .first()
                        .map(|w| w.start)
                        .unwrap_or(line.start);
                    let end = normalized_words
                        .last()
                        .and_then(|w| w.end)
                        .unwrap_or(fallback_end)
                        .max(start + 0.1);
                    let sum: f64 = normalized_words
                        .iter()
                        .map(|w| (w.end.unwrap_or(w.start + 0.25) - w.start).max(0.08))
                        .sum();
                    let average = (sum / normalized_words.len() as f64).max(0.08);
                    return RenderLine {
                        index,
                        start,
                        end,
                        text: line.text.clone(),
                        words: normalized_words,
                        is_word_synced: true,
                        average_word_duration: average,
                    };
                }

                let paced =
                    distribute_words_for_display(&line.text, line.start, fallback_end, index);
                let end = paced
                    .last()
                    .and_then(|w| w.end)
                    .unwrap_or(fallback_end)
                    .max(line.start + 0.2);
                let average = if paced.is_empty() {
                    0.35
                } else {
                    let sum: f64 = paced
                        .iter()
                        .map(|w| (w.end.unwrap_or(w.start + 0.25) - w.start).max(0.08))
                        .sum();
                    (sum / paced.len() as f64).max(0.08)
                };
                RenderLine {
                    index,
                    start: line.start,
                    end,
                    text: line.text.clone(),
                    words: paced,
                    is_word_synced: false,
                    average_word_duration: average,
                }
            })
            .collect()
    }

    /// Mirrors Swift `RenderStageData.currentLineIndex` (`AnimationEngine.swift:75-83`).
    pub fn current_line_index(
        lines: &[RenderLine],
        position: f64,
        is_plain: bool,
    ) -> Option<usize> {
        if lines.is_empty() {
            return None;
        }
        if is_plain {
            return Some(0);
        }
        let mut found = None;
        for (idx, line) in lines.iter().enumerate() {
            if line.start <= position + 0.05 {
                found = Some(idx);
            }
        }
        found
    }

    /// Mirrors Swift `RenderStageData.activeMoment` (`AnimationEngine.swift:90-108`).
    pub fn active_moment(
        lines: &[RenderLine],
        position: f64,
        is_plain: bool,
    ) -> Option<RenderMoment> {
        if is_plain {
            return None;
        }
        let mut found = None;
        for (idx, line) in lines.iter().enumerate() {
            let line_first_start = line.words.first().map(|w| w.start).unwrap_or(line.start);
            if line_first_start <= position {
                found = Some(idx);
            }
        }
        let found = found?;
        let line = &lines[found];
        let first = line.words.first()?;
        let last = line.words.last()?;
        let last_end = last.end.unwrap_or(last.start + 0.45);
        let fade_out = AnimationMath::smoothstep((position - last_end) / 0.85);
        Some(RenderMoment {
            index: found,
            line: line.clone(),
            start: first.start,
            end: last_end,
            fade_out,
            average_length: line.average_word_duration,
        })
    }

    /// Read-only helper combining `PlaybackClock` position with `active_moment`.
    pub fn active_moment_for_clock(
        clock: &PlaybackClock,
        lines: &[RenderLine],
        is_plain: bool,
        uptime: f64,
        offset: f64,
        output_latency: f64,
    ) -> Option<RenderMoment> {
        let pos = clock.position(uptime, offset, output_latency);
        Self::active_moment(lines, pos, is_plain)
    }
}

fn distribute_words_for_display(text: &str, start: f64, end: f64, seed: usize) -> Vec<LyricWord> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let total: usize = tokens.iter().map(|t| t.chars().count().max(1)).sum();
    if total == 0 {
        return Vec::new();
    }
    let span = (end - start).max(0.4);
    let mut cursor = start;
    tokens
        .into_iter()
        .enumerate()
        .map(|(index, token)| {
            let share = span * token.chars().count().max(1) as f64 / total as f64;
            let word_end = cursor + share;
            let id = deterministic_uuid(seed as i64 * 1000 + index as i64);
            let word = LyricWord {
                id,
                text: token.to_string(),
                start: cursor,
                end: Some(word_end),
            };
            cursor = word_end;
            word
        })
        .collect()
}

fn deterministic_uuid(seed: i64) -> Uuid {
    let a = seed.wrapping_mul(0x9E37_79B1).wrapping_add(1) as u64;
    let b = seed.wrapping_mul(0x85EB_CA77).wrapping_add(7) as u64;
    let bytes = [
        ((a >> 56) & 0xff) as u8,
        ((a >> 48) & 0xff) as u8,
        ((a >> 40) & 0xff) as u8,
        ((a >> 32) & 0xff) as u8,
        ((a >> 24) & 0xff) as u8,
        ((a >> 16) & 0xff) as u8,
        (((a >> 8) & 0x0f) | 0x40) as u8,
        (a & 0xff) as u8,
        (((b >> 56) & 0x3f) | 0x80) as u8,
        ((b >> 48) & 0xff) as u8,
        ((b >> 40) & 0xff) as u8,
        ((b >> 32) & 0xff) as u8,
        ((b >> 24) & 0xff) as u8,
        ((b >> 16) & 0xff) as u8,
        ((b >> 8) & 0xff) as u8,
        (b & 0xff) as u8,
    ];
    Uuid::from_bytes(bytes)
}

/// Mirrors Swift `AnimationMath` (`AnimationEngine.swift:189-302`).
pub struct AnimationMath;

impl AnimationMath {
    pub fn clamp(value: f64, lower: f64, upper: f64) -> f64 {
        value.max(lower).min(upper)
    }

    pub fn smoothstep(value: f64) -> f64 {
        let x = Self::clamp(value, 0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }

    pub fn ease_out_cubic(value: f64) -> f64 {
        let x = Self::clamp(value, 0.0, 1.0);
        1.0 - (1.0 - x).powi(3)
    }

    pub fn ease_out_quad(value: f64) -> f64 {
        let x = Self::clamp(value, 0.0, 1.0);
        1.0 - (1.0 - x).powi(2)
    }

    pub fn landing_kick(age: f64) -> f64 {
        if !(age >= 0.0) {
            return 0.0;
        }
        (-age / 0.16).exp() * (15.0 * age + std::f64::consts::PI).cos()
    }

    pub fn constellation_kick(age: f64) -> f64 {
        if !(age >= 0.0) {
            return 0.0;
        }
        (-age / 0.30).exp() * (8.0 * age + std::f64::consts::PI).cos()
    }

    pub fn seeded(a: i64, b: i64) -> f64 {
        let mut x = a
            .wrapping_mul(92_821)
            .wrapping_add(b.wrapping_mul(68_917))
            .wrapping_add(1) as u64;
        x ^= x >> 33;
        x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
        x ^= x >> 33;
        x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        x ^= x >> 33;
        (x % 1_000_000) as f64 / 1_000_000.0
    }

    pub fn stable_seed(text: &str) -> i64 {
        let mut hash: i64 = 5381;
        for byte in text.bytes() {
            hash = hash.wrapping_mul(33).wrapping_add(byte as i64);
        }
        hash
    }

    /// Portable luminance check mirroring Swift `AnimationMath.readableOn(_:)`:
    /// returns `true` when dark foreground text should be used over `(r, g, b)` sRGB background.
    pub fn should_use_dark_foreground(r: f64, g: f64, b: f64) -> bool {
        let brightness = 0.299 * r + 0.587 * g + 0.114 * b;
        brightness > 0.62
    }

    pub fn point_on_polyline(points: &[Point2D], t: f64) -> Point2D {
        if points.is_empty() {
            return Point2D::default();
        }
        if points.len() == 1 {
            return points[0];
        }
        let scaled = Self::clamp(t, 0.0, 1.0) * (points.len() - 1) as f64;
        let index = (scaled as usize).min(points.len() - 2);
        let fraction = scaled - index as f64;
        Point2D {
            x: points[index].x + (points[index + 1].x - points[index].x) * fraction,
            y: points[index].y + (points[index + 1].y - points[index].y) * fraction,
        }
    }

    pub fn segments_cross(a1: Point2D, a2: Point2D, b1: Point2D, b2: Point2D) -> bool {
        let side = |p: Point2D, q: Point2D, r: Point2D| {
            (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x)
        };
        let d1 = side(b1, b2, a1);
        let d2 = side(b1, b2, a2);
        let d3 = side(a1, a2, b1);
        let d4 = side(a1, a2, b2);
        ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
            && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    }
}

/// Mirrors Swift `MotionEasing` (`MotionPrimitives.swift:5-108`).
pub struct MotionEasing;

impl MotionEasing {
    pub fn clamp01(x: f64) -> f64 {
        x.max(0.0).min(1.0)
    }

    pub fn ease_out_quad(t: f64) -> f64 {
        let x = Self::clamp01(t);
        1.0 - (1.0 - x) * (1.0 - x)
    }

    pub fn ease_out_cubic(t: f64) -> f64 {
        let x = Self::clamp01(t);
        let inv = 1.0 - x;
        1.0 - inv * inv * inv
    }

    pub fn ease_out_quart(t: f64) -> f64 {
        let x = Self::clamp01(t);
        let inv = 1.0 - x;
        1.0 - inv * inv * inv * inv
    }

    pub fn ease_out_quint(t: f64) -> f64 {
        let x = Self::clamp01(t);
        let inv = 1.0 - x;
        1.0 - inv * inv * inv * inv * inv
    }

    pub fn ease_out_expo(t: f64) -> f64 {
        let x = Self::clamp01(t);
        if x >= 0.999 {
            1.0
        } else {
            1.0 - 2.0_f64.powf(-10.0 * x)
        }
    }

    pub fn ease_out_circ(t: f64) -> f64 {
        let x = Self::clamp01(t);
        let m = x - 1.0;
        (1.0 - m * m).max(0.0).sqrt()
    }

    pub fn ease_in_quad(t: f64) -> f64 {
        let x = Self::clamp01(t);
        x * x
    }

    pub fn ease_in_cubic(t: f64) -> f64 {
        let x = Self::clamp01(t);
        x * x * x
    }

    pub fn ease_in_quart(t: f64) -> f64 {
        let x = Self::clamp01(t);
        x * x * x * x
    }

    pub fn ease_in_expo(t: f64) -> f64 {
        let x = Self::clamp01(t);
        if x <= 0.001 {
            0.0
        } else {
            2.0_f64.powf(10.0 * x - 10.0)
        }
    }

    pub fn ease_in_out_cubic(t: f64) -> f64 {
        let x = Self::clamp01(t);
        if x < 0.5 {
            4.0 * x * x * x
        } else {
            1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
        }
    }

    pub fn ease_in_out_quart(t: f64) -> f64 {
        let x = Self::clamp01(t);
        if x < 0.5 {
            8.0 * x * x * x * x
        } else {
            1.0 - (-2.0 * x + 2.0).powi(4) / 2.0
        }
    }

    pub fn ease_out_back(t: f64, overshoot: f64) -> f64 {
        let x = Self::clamp01(t);
        let c1 = overshoot;
        let c3 = c1 + 1.0;
        let m = x - 1.0;
        1.0 + c3 * m * m * m + c1 * m * m
    }

    pub fn ease_in_back(t: f64, anticipation: f64) -> f64 {
        let x = Self::clamp01(t);
        let c1 = anticipation;
        let c3 = c1 + 1.0;
        c3 * x * x * x - c1 * x * x
    }

    pub fn anticipate_and_launch(t: f64, dip_fraction: f64, dip_amount: f64) -> f64 {
        let x = Self::clamp01(t);
        if x <= dip_fraction {
            let u = x / dip_fraction.max(0.01);
            -(u * std::f64::consts::PI).sin() * dip_amount
        } else {
            let u = (x - dip_fraction) / (1.0 - dip_fraction).max(0.01);
            Self::ease_out_expo(u)
        }
    }

    pub fn spring_settle(age: f64, stiffness: f64, damping: f64) -> f64 {
        if !(age > 0.0) {
            return 0.0;
        }
        1.0 - (-age / damping.max(0.04)).exp() * (age * stiffness).cos()
    }

    pub fn damped_impact(age: f64, decay: f64, freq: f64) -> f64 {
        if !(age > 0.0) {
            return 0.0;
        }
        (-age / decay.max(0.04)).exp() * (age * freq).sin()
    }
}

/// Portable computed state mirroring Swift `SpringWordIcon` (`AnimationEngine.swift:449-464`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringWordIconState {
    pub scale: f64,
    pub rotation_degrees: f64,
    pub opacity: f64,
}

impl SpringWordIconState {
    pub fn evaluate(age: f64) -> Self {
        let clamped_age = age.max(0.0);
        let settle = 1.0 - (-clamped_age / 0.12).exp() * (16.0 * clamped_age).cos();
        let tilt = -14.0 * (-clamped_age / 0.18).exp();
        let opacity = AnimationMath::clamp(clamped_age / 0.08, 0.0, 1.0);
        Self {
            scale: settle.max(0.2),
            rotation_degrees: tilt,
            opacity,
        }
    }
}

/// Mirrors Swift `MotionPhaseTimeline` (`MotionPrimitives.swift:325-398`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionPhaseTimeline {
    pub position: f64,
    pub line_start: f64,
    pub line_end: f64,
    pub enter_duration: f64,
    pub exit_duration: f64,
    pub is_plain: bool,
}

impl MotionPhaseTimeline {
    pub fn line_span(&self) -> f64 {
        (self.line_end - self.line_start).max(0.35)
    }

    pub fn raw_progress(&self) -> f64 {
        if self.is_plain {
            return 0.5;
        }
        MotionEasing::clamp01((self.position - self.line_start) / self.line_span())
    }

    pub fn enter_linear(&self) -> f64 {
        if self.is_plain {
            return 1.0;
        }
        let safe_enter = self.enter_duration.min(self.line_span() * 0.55);
        MotionEasing::clamp01((self.position - self.line_start) / safe_enter.max(0.12))
    }

    pub fn enter_eased(&self) -> f64 {
        MotionEasing::ease_out_expo(self.enter_linear())
    }

    pub fn enter_back(&self) -> f64 {
        MotionEasing::ease_out_back(self.enter_linear(), 1.45)
    }

    pub fn exit_linear(&self) -> f64 {
        if self.is_plain {
            return 0.0;
        }
        let safe_exit = self.exit_duration.min(self.line_span() * 0.35);
        let remaining = self.line_end - self.position;
        MotionEasing::clamp01(1.0 - remaining / safe_exit.max(0.12))
    }

    pub fn exit_eased(&self) -> f64 {
        MotionEasing::ease_in_cubic(self.exit_linear())
    }

    pub fn exit_expo(&self) -> f64 {
        MotionEasing::ease_in_expo(self.exit_linear())
    }

    pub fn presence_opacity(&self) -> f64 {
        if self.is_plain {
            return 1.0;
        }
        let fade_in = MotionEasing::ease_out_quad(self.enter_linear() / 0.45);
        let fade_out = 1.0 - MotionEasing::ease_in_cubic(self.exit_linear());
        MotionEasing::clamp01(fade_in * fade_out)
    }

    pub fn stagger_enter(&self, index: usize, count: usize, max_total: f64, per_item: f64) -> f64 {
        if self.is_plain {
            return 1.0;
        }
        let step = if count <= 1 {
            0.0
        } else {
            (max_total / count.saturating_sub(1).max(1) as f64).min(0.075)
        };
        let delay = index as f64 * step;
        MotionEasing::clamp01((self.position - (self.line_start + delay)) / per_item.max(0.14))
    }

    pub fn stagger_exit(&self, index: usize, count: usize, max_total: f64) -> f64 {
        if self.is_plain || self.exit_linear() <= 0.0 {
            return 0.0;
        }
        let step = if count <= 1 {
            0.0
        } else {
            (max_total / count.saturating_sub(1).max(1) as f64).min(0.04)
        };
        let delay = index as f64 * step;
        let remaining = self.line_end - self.position;
        let window = self.exit_duration.max(0.12);
        MotionEasing::clamp01(1.0 - (remaining - delay) / window)
    }

    pub fn word_enter(&self, word: &LyricWord, duration: f64) -> f64 {
        if self.is_plain {
            return 1.0;
        }
        MotionEasing::clamp01((self.position - word.start) / duration.max(0.10))
    }

    pub fn word_age(&self, word: &LyricWord) -> f64 {
        if self.is_plain {
            0.8
        } else {
            (self.position - word.start).max(0.0)
        }
    }
}

/// Portable transition calculations from Swift `PresetRenderContext` (`PresetLibrary.swift:140-225`).
pub struct PresetTransition;

impl PresetTransition {
    pub fn effective_intensity(
        intensity: f64,
        section_intensity: f64,
        is_live_audio: bool,
        beat_intensity: f64,
    ) -> f64 {
        let live_boost = if is_live_audio {
            1.0 + beat_intensity * 0.35
        } else {
            1.0
        };
        AnimationMath::clamp(
            intensity * (0.68 + section_intensity * 0.52) * live_boost,
            0.25,
            1.9,
        )
    }

    pub fn line_entry_progress(
        line: Option<&RenderLine>,
        position: f64,
        preset: AnimationPresetID,
        duration_scale: f64,
        is_plain: bool,
    ) -> f64 {
        let Some(line) = line else { return 1.0 };
        if is_plain {
            return 1.0;
        }
        let entry_dur = (preset.descriptor().entry_duration * duration_scale).max(0.12);
        AnimationMath::clamp((position - line.start) / entry_dur, 0.0, 1.0)
    }

    pub fn line_exit_progress(
        line: Option<&RenderLine>,
        position: f64,
        preset: AnimationPresetID,
        duration_scale: f64,
        is_plain: bool,
    ) -> f64 {
        let Some(line) = line else { return 0.0 };
        if is_plain {
            return 0.0;
        }
        let exit_dur = (preset.descriptor().exit_duration * duration_scale).max(0.14);
        let remaining = line.end - position;
        AnimationMath::clamp(1.0 - remaining / exit_dur, 0.0, 1.0)
    }

    pub fn phase_for_line(
        line: &RenderLine,
        position: f64,
        preset: AnimationPresetID,
        duration_scale: f64,
        is_plain: bool,
    ) -> MotionPhaseTimeline {
        let desc = preset.descriptor();
        MotionPhaseTimeline {
            position,
            line_start: line.start,
            line_end: line.end,
            enter_duration: (desc.entry_duration * duration_scale).max(0.16),
            exit_duration: (desc.exit_duration * duration_scale).max(0.16),
            is_plain,
        }
    }

    pub fn word_entry(
        word: &LyricWord,
        position: f64,
        preset: AnimationPresetID,
        duration_scale: f64,
        default_span: Option<f64>,
        is_plain: bool,
    ) -> f64 {
        if is_plain {
            return 1.0;
        }
        let span = default_span.unwrap_or(preset.descriptor().entry_duration);
        let dur = (span * duration_scale).max(0.10);
        AnimationMath::clamp((position - word.start) / dur, 0.0, 1.0)
    }
}

/// Mirrors Swift `MusicalSection` (`MusicAwareDirector.swift:3-30`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MusicalSection {
    #[serde(rename = "Intro")]
    Intro,
    #[serde(rename = "Verse")]
    Verse,
    #[serde(rename = "Pre-Chorus")]
    PreChorus,
    #[serde(rename = "Chorus")]
    Chorus,
    #[serde(rename = "Post-Chorus")]
    PostChorus,
    #[serde(rename = "Bridge")]
    Bridge,
    #[serde(rename = "Outro")]
    Outro,
    #[serde(rename = "Standard")]
    Unknown,
}

impl MusicalSection {
    pub const fn default_energy(self) -> f64 {
        match self {
            Self::Intro => 0.36,
            Self::Verse => 0.50,
            Self::PreChorus => 0.70,
            Self::Chorus => 0.96,
            Self::PostChorus => 0.80,
            Self::Bridge => 0.62,
            Self::Outro => 0.34,
            Self::Unknown => 0.55,
        }
    }

    pub const fn is_high_energy(self) -> bool {
        matches!(self, Self::Chorus | Self::PostChorus | Self::PreChorus)
    }
}

/// Mirrors Swift `AnalyzedLineMeta` (`MusicAwareDirector.swift:32-39`).
#[derive(Debug, Clone, PartialEq)]
pub struct AnalyzedLineMeta {
    pub index: usize,
    pub section: MusicalSection,
    pub intensity: f64,
    pub has_explicit_tag: bool,
    pub word_density: f64,
    pub is_repeated: bool,
}

/// Mirrors Swift `SectionAnalysis` (`MusicAwareDirector.swift:41-53`).
#[derive(Debug, Clone, PartialEq)]
pub struct SectionAnalysis {
    pub lines: Vec<AnalyzedLineMeta>,
    pub has_confident_sections: bool,
    pub estimated_beat_interval: f64,
    pub source_summary: String,
}

impl SectionAnalysis {
    pub fn meta(&self, line_index: usize) -> AnalyzedLineMeta {
        self.lines
            .get(line_index)
            .cloned()
            .unwrap_or(AnalyzedLineMeta {
                index: line_index,
                section: MusicalSection::Unknown,
                intensity: 0.55,
                has_explicit_tag: false,
                word_density: 2.0,
                is_repeated: false,
            })
    }
}

/// Mirrors Swift `MusicStructureAnalyzer` (`MusicAwareDirector.swift:55-204`).
pub struct MusicStructureAnalyzer;

impl MusicStructureAnalyzer {
    pub fn analyze(document: &LyricDocument, known_bpm: Option<f64>) -> SectionAnalysis {
        let valid_bpm = known_bpm.filter(|bpm| (40.0..=220.0).contains(bpm));
        let lyric_lines = &document.lines;
        if lyric_lines.is_empty() {
            return SectionAnalysis {
                lines: Vec::new(),
                has_confident_sections: false,
                estimated_beat_interval: valid_bpm.map(|b| 60.0 / b).unwrap_or(0.55),
                source_summary: "No lines".to_string(),
            };
        }

        if document.timing == LyricTiming::Plain {
            let meta = (0..lyric_lines.len())
                .map(|index| AnalyzedLineMeta {
                    index,
                    section: MusicalSection::Unknown,
                    intensity: 0.5,
                    has_explicit_tag: false,
                    word_density: 1.5,
                    is_repeated: false,
                })
                .collect();
            return SectionAnalysis {
                lines: meta,
                has_confident_sections: false,
                estimated_beat_interval: valid_bpm.map(|b| 60.0 / b).unwrap_or(0.60),
                source_summary: "Unsynced fallback".to_string(),
            };
        }

        let mut normalized_texts = Vec::with_capacity(lyric_lines.len());
        let mut counts: HashMap<String, usize> = HashMap::new();
        for line in lyric_lines {
            let norm = normalizer::normalize(&line.text);
            if norm.split(' ').filter(|t| !t.is_empty()).count() >= 3 {
                *counts.entry(norm.clone()).or_insert(0) += 1;
            }
            normalized_texts.push(norm);
        }

        let mut explicit_sections: Vec<Option<MusicalSection>> = vec![None; lyric_lines.len()];
        let mut found_explicit = false;
        for (idx, line) in lyric_lines.iter().enumerate() {
            if let Some(caps) = EXPLICIT_SECTION_TAG_REGEX.captures(&line.text) {
                if let Some(tag) = caps.get(1) {
                    explicit_sections[idx] = Some(parse_section_tag(tag.as_str()));
                    found_explicit = true;
                }
            }
        }

        let mut repeated_flags = vec![false; lyric_lines.len()];
        let mut repeated_count = 0usize;
        for (idx, norm) in normalized_texts.iter().enumerate() {
            if counts.get(norm).copied().unwrap_or(0) >= 2 {
                repeated_flags[idx] = true;
                repeated_count += 1;
            }
        }

        let mut onset_deltas = Vec::new();
        let mut word_densities = Vec::with_capacity(lyric_lines.len());
        for (idx, line) in lyric_lines.iter().enumerate() {
            let next_start = if idx + 1 < lyric_lines.len() {
                lyric_lines[idx + 1].start
            } else {
                line.start + 3.5
            };
            let span = (next_start - line.start).min(8.0).max(0.6);
            let word_count = if line.words.is_empty() {
                line.text.split_whitespace().count().max(1)
            } else {
                line.words.len().max(1)
            };
            word_densities.push(word_count as f64 / span);
            if !line.words.is_empty() {
                for w_idx in 1..line.words.len() {
                    let delta = line.words[w_idx].start - line.words[w_idx - 1].start;
                    if (0.22..=1.25).contains(&delta) {
                        onset_deltas.push(delta);
                    }
                }
            } else if idx > 0 {
                let gap = line.start - lyric_lines[idx - 1].start;
                if (0.45..=4.0).contains(&gap) {
                    onset_deltas.push(gap / 4.0);
                }
            }
        }

        let avg_density = word_densities.iter().sum::<f64>() / word_densities.len().max(1) as f64;
        onset_deltas.sort_by(|a, b| a.total_cmp(b));
        let estimated_beat = if let Some(bpm) = valid_bpm {
            60.0 / bpm
        } else if !onset_deltas.is_empty() {
            let median = onset_deltas[onset_deltas.len() / 2];
            median.max(0.32).min(0.85)
        } else {
            0.54
        };

        let has_repeated_chorus = repeated_count >= (lyric_lines.len() / 8).max(3);
        let confident = found_explicit || has_repeated_chorus;

        let mut analyzed = Vec::with_capacity(lyric_lines.len());
        let mut current_explicit: Option<MusicalSection> = None;
        let total = lyric_lines.len();
        for (idx, _line) in lyric_lines.iter().enumerate() {
            if let Some(exp) = explicit_sections[idx] {
                current_explicit = Some(exp);
            }
            let is_repeated = repeated_flags[idx];
            let ratio = idx as f64 / total.saturating_sub(1).max(1) as f64;
            let density_factor = AnimationMath::clamp(
                word_densities[idx] / (avg_density * 1.45).max(0.8),
                0.15,
                1.0,
            );

            let section = if let Some(exp) = current_explicit {
                exp
            } else if !confident {
                MusicalSection::Unknown
            } else if is_repeated {
                MusicalSection::Chorus
            } else if idx <= 1 {
                MusicalSection::Intro
            } else if idx + 1 < total && repeated_flags[idx + 1] && !is_repeated {
                MusicalSection::PreChorus
            } else if idx > 0 && repeated_flags[idx - 1] && !is_repeated && ratio < 0.85 {
                MusicalSection::PostChorus
            } else if ratio >= 0.90 {
                MusicalSection::Outro
            } else if (0.62..0.82).contains(&ratio) && !is_repeated {
                MusicalSection::Bridge
            } else {
                MusicalSection::Verse
            };

            let intensity = AnimationMath::clamp(
                section.default_energy() * 0.68 + density_factor * 0.32,
                0.25,
                1.0,
            );
            analyzed.push(AnalyzedLineMeta {
                index: idx,
                section,
                intensity,
                has_explicit_tag: explicit_sections[idx].is_some(),
                word_density: word_densities[idx],
                is_repeated,
            });
        }

        let base_summary = if found_explicit {
            "Explicit section tags"
        } else if has_repeated_chorus {
            "Detected repeated chorus structure"
        } else {
            "Conservative fallback (no section tags)"
        };
        let source_summary = match valid_bpm {
            Some(bpm) => format!("{base_summary} · {} BPM", bpm.round() as i64),
            None => base_summary.to_string(),
        };
        SectionAnalysis {
            lines: analyzed,
            has_confident_sections: confident,
            estimated_beat_interval: estimated_beat,
            source_summary,
        }
    }

    /// Mirrors Swift `MusicStructureAnalyzer.beatPulse(at:beatInterval:isPlaying:)`.
    pub fn beat_pulse(time: f64, beat_interval: f64, is_playing: bool) -> f64 {
        if !is_playing || !(beat_interval > 0.1) {
            return 0.0;
        }
        let phase = (time / beat_interval) % 1.0;
        let positive = if phase < 0.0 { phase + 1.0 } else { phase };
        (-positive * 5.2).exp()
    }
}

fn parse_section_tag(raw: &str) -> MusicalSection {
    let lower = raw.to_lowercase().replace(' ', "-");
    if lower.contains("pre") {
        MusicalSection::PreChorus
    } else if lower.contains("post") {
        MusicalSection::PostChorus
    } else if lower.contains("intro") {
        MusicalSection::Intro
    } else if lower.contains("verse") {
        MusicalSection::Verse
    } else if lower.contains("chorus") || lower.contains("hook") || lower.contains("refrain") {
        MusicalSection::Chorus
    } else if lower.contains("bridge") {
        MusicalSection::Bridge
    } else if lower.contains("outro") {
        MusicalSection::Outro
    } else {
        MusicalSection::Unknown
    }
}

/// Mirrors Swift `MusicAwareDirector` (`MusicAwareDirector.swift:206-234`).
pub struct MusicAwareDirector;

impl MusicAwareDirector {
    pub fn preset(
        section: MusicalSection,
        intensity: f64,
        fallback: AnimationPresetID,
        track_seed: i64,
    ) -> AnimationPresetID {
        match section {
            MusicalSection::Intro => {
                if track_seed % 2 == 0 {
                    AnimationPresetID::BlurReveal
                } else {
                    AnimationPresetID::SpotlightReveal
                }
            }
            MusicalSection::Verse => {
                const POOL: &[AnimationPresetID] = &[
                    AnimationPresetID::DepthParallax,
                    AnimationPresetID::TypewriterReveal,
                    AnimationPresetID::BlurReveal,
                    AnimationPresetID::LetterCascade,
                ];
                POOL[(track_seed.unsigned_abs() as usize) % POOL.len()]
            }
            MusicalSection::PreChorus => {
                if intensity > 0.72 {
                    AnimationPresetID::VerticalShutter
                } else {
                    AnimationPresetID::LetterSqueeze
                }
            }
            MusicalSection::Chorus => {
                const POOL: &[AnimationPresetID] = &[
                    AnimationPresetID::WordSlam,
                    AnimationPresetID::RadialBurst,
                    AnimationPresetID::ParticleFormation,
                    AnimationPresetID::ElasticPop,
                    AnimationPresetID::KineticStack,
                ];
                POOL[(track_seed.wrapping_add(1).unsigned_abs() as usize) % POOL.len()]
            }
            MusicalSection::PostChorus => {
                if intensity > 0.78 {
                    AnimationPresetID::NeonFlicker
                } else {
                    AnimationPresetID::WaveTypography
                }
            }
            MusicalSection::Bridge => {
                const POOL: &[AnimationPresetID] = &[
                    AnimationPresetID::LiquidMorph,
                    AnimationPresetID::SmokeAndEmbers,
                    AnimationPresetID::EchoTrail,
                    AnimationPresetID::ScrambleDecode,
                ];
                POOL[(track_seed.wrapping_add(2).unsigned_abs() as usize) % POOL.len()]
            }
            MusicalSection::Outro => AnimationPresetID::CinematicZoom,
            MusicalSection::Unknown => fallback,
        }
    }
}
