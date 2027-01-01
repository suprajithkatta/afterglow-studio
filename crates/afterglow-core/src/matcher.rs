use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::{LyricDocument, LyricTiming};
use crate::normalizer;

/// Mirrors Swift `LyricsSearchQuery` in `LyricsDiscovery.swift`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LyricsSearchQuery {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Option<f64>,
    pub isrc: Option<String>,
}

impl LyricsSearchQuery {
    pub fn new(title: impl Into<String>, artist: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration: None,
            isrc: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        normalize_query(&self.title).is_empty()
            && normalize_query(&self.artist).is_empty()
            && normalize_query(&self.album).is_empty()
    }
}

pub fn normalize_query(value: &str) -> String {
    normalizer::normalize(value)
}

/// Minimal track identity metadata used by `match_track` (mirrors Swift `PlaybackSnapshot` fields).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackIdentity {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub track_identifier: Option<String>,
    pub isrc: Option<String>,
}

impl TrackIdentity {
    pub fn identity_key(&self) -> String {
        normalizer::identity_key(&self.artist, &self.title)
    }
}

impl LyricDocument {
    /// Mirrors Swift `LyricDocument.identity` (`TrackTextNormalizer.normalize` on artist/title).
    pub fn identity(&self) -> String {
        normalizer::identity_key(&self.artist, &self.title)
    }

    /// Mirrors Swift `LyricDocument.identityKey(artist:title:)`.
    pub fn identity_key(artist: &str, title: &str) -> String {
        normalizer::identity_key(artist, title)
    }
}

/// Mirrors Swift `LyricsSearchResult` in `LyricsDiscovery.swift`.
#[derive(Debug, Clone, PartialEq)]
pub struct LyricsSearchResult {
    pub document: LyricDocument,
    pub provider_name: String,
    pub confidence: f64,
}

impl LyricsSearchResult {
    pub fn id(&self) -> Uuid {
        self.document.id
    }

    pub fn has_synchronized_lyrics(&self) -> bool {
        self.document.timing != LyricTiming::Plain
    }
}

/// Mirrors Swift `LyricsConfidenceBreakdown` in `UniversalLyricsEngine.swift`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsConfidenceBreakdown {
    pub isrc_match: bool,
    pub title_score: f64,
    pub artist_score: f64,
    pub album_score: f64,
    pub duration_score: f64,
    pub timing_bonus: f64,
    pub total: f64,
}

impl LyricsConfidenceBreakdown {
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.isrc_match {
            parts.push("ISRC exact".to_string());
        }
        parts.push(format!("title {:.0}%", self.title_score * 100.0));
        if self.artist_score != 0.0 {
            parts.push(format!("artist {:+.0}%", self.artist_score * 100.0));
        }
        if self.album_score > 0.0 {
            parts.push(format!("album +{:.0}%", self.album_score * 100.0));
        }
        if self.duration_score != 0.0 {
            parts.push(format!("duration {:+.0}%", self.duration_score * 100.0));
        }
        if self.timing_bonus > 0.0 {
            parts.push(format!("timing +{:.0}%", self.timing_bonus * 100.0));
        }
        parts.join(" · ")
    }
}

/// Normalizes an ISRC to uppercase alphanumerics; returns `None` if empty.
pub fn normalize_isrc(value: Option<&str>) -> Option<String> {
    let raw = value?;
    let normalized: String = raw
        .to_uppercase()
        .chars()
        .filter(|c| c.is_alphabetic() || c.is_numeric())
        .collect();
    if normalized.is_empty() {
        None
    } else {
        Some(normalized)
    }
}

/// Mirrors Swift `TrackMatcher.match(_:in:)` in `LyricsDiscovery.swift`.
pub fn match_track<'a>(
    track: &TrackIdentity,
    documents: &'a [LyricDocument],
) -> Option<&'a LyricDocument> {
    if let Some(isrc) = normalize_isrc(track.isrc.as_deref()) {
        let isrc_matches: Vec<&LyricDocument> = documents
            .iter()
            .filter(|doc| normalize_isrc(doc.isrc.as_deref()).as_deref() == Some(isrc.as_str()))
            .collect();
        if isrc_matches.len() == 1 {
            return Some(isrc_matches[0]);
        }
        if isrc_matches.len() > 1 {
            return None;
        }
    }

    if let Some(identifier) = track.track_identifier.as_deref() {
        if !identifier.is_empty() {
            let id_matches: Vec<&LyricDocument> = documents
                .iter()
                .filter(|doc| doc.track_identifier.as_deref() == Some(identifier))
                .collect();
            if id_matches.len() == 1 {
                return Some(id_matches[0]);
            }
        }
    }

    let target_identity = track.identity_key();
    let exact_matches: Vec<&LyricDocument> = documents
        .iter()
        .filter(|doc| doc.identity() == target_identity)
        .collect();
    if exact_matches.len() == 1 {
        return Some(exact_matches[0]);
    }
    if exact_matches.len() > 1 {
        let mut ranked: Vec<(&LyricDocument, f64)> = exact_matches
            .into_iter()
            .map(|doc| (doc, metadata_confidence(track, doc)))
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        if ranked[0].1 > 0.0 && (ranked.len() == 1 || ranked[0].1 > ranked[1].1) {
            return Some(ranked[0].0);
        }
        return None;
    }

    let title_key = normalize_query(&track.title);
    let title_only: Vec<&LyricDocument> = documents
        .iter()
        .filter(|doc| doc.artist.is_empty() && normalize_query(&doc.title) == title_key)
        .collect();
    let artist_specific = documents
        .iter()
        .any(|doc| !doc.artist.is_empty() && normalize_query(&doc.title) == title_key);
    if title_only.len() == 1 && !artist_specific {
        Some(title_only[0])
    } else {
        None
    }
}

/// Mirrors Swift `TrackMatcher.searchConfidence(_:document:)` in `LyricsDiscovery.swift`.
pub fn search_confidence(query: &LyricsSearchQuery, document: &LyricDocument) -> Option<f64> {
    if let (Some(q_isrc), Some(d_isrc)) = (
        normalize_isrc(query.isrc.as_deref()),
        normalize_isrc(document.isrc.as_deref()),
    ) {
        return if q_isrc == d_isrc { Some(1.0) } else { None };
    }

    let q_title = normalize_query(&query.title);
    let q_artist = normalize_query(&query.artist);
    let q_album = normalize_query(&query.album);
    let d_title = normalize_query(&document.title);
    let d_artist = normalize_query(&document.artist);
    let d_album = normalize_query(document.album.as_deref().unwrap_or(""));

    if d_title.is_empty() {
        return None;
    }

    let mut score = 0.0;
    let mut has_match = false;

    if !q_title.is_empty() {
        if q_title == d_title {
            score += 0.66;
            has_match = true;
        } else if d_title.contains(&q_title) || q_title.contains(&d_title) {
            score += 0.44;
            has_match = true;
        } else {
            let overlap = token_overlap_left(&q_title, &d_title);
            if overlap < 0.5 {
                return None;
            }
            score += 0.28 * overlap;
            has_match = true;
        }
    }

    if !q_artist.is_empty() {
        if q_artist == d_artist {
            score += 0.25;
            has_match = true;
        } else if !d_artist.is_empty()
            && (d_artist.contains(&q_artist) || q_artist.contains(&d_artist))
        {
            score += 0.16;
            has_match = true;
        } else if !d_artist.is_empty() {
            score -= 0.12;
        }
    }

    if !q_album.is_empty() {
        if q_album == d_album {
            score += 0.07;
            has_match = true;
        } else if !d_album.is_empty() && (d_album.contains(&q_album) || q_album.contains(&d_album))
        {
            score += 0.04;
            has_match = true;
        } else if !d_album.is_empty() {
            score -= 0.04;
        }
    }

    if let (Some(q_dur), Some(d_dur)) = (query.duration, document.duration) {
        let diff = (q_dur - d_dur).abs();
        if diff <= 3.0 {
            score += 0.02;
        } else if diff <= 12.0 {
            score += 0.01;
        } else if diff > 90.0 {
            score -= 0.05;
        }
    }

    if has_match {
        Some(score.clamp(0.0, 1.0))
    } else {
        None
    }
}

/// Mirrors Swift `LocalLibraryLyricsProvider.search(...)` + `LyricsDiscoveryEngine` dedupe/sort.
pub fn search_local_library(
    query: &LyricsSearchQuery,
    documents: &[LyricDocument],
) -> Vec<LyricsSearchResult> {
    if query.is_empty() {
        return Vec::new();
    }

    let mut unique: HashMap<Uuid, LyricsSearchResult> = HashMap::new();
    for doc in documents {
        if let Some(confidence) = search_confidence(query, doc) {
            let candidate = LyricsSearchResult {
                document: doc.clone(),
                provider_name: "Local library".to_string(),
                confidence,
            };
            match unique.get(&candidate.id()) {
                Some(current) if current.confidence >= candidate.confidence => {}
                _ => {
                    unique.insert(candidate.id(), candidate);
                }
            }
        }
    }

    let mut results: Vec<LyricsSearchResult> = unique.into_values().collect();
    results.sort_by(|a, b| {
        b.confidence
            .total_cmp(&a.confidence)
            .then_with(|| {
                b.has_synchronized_lyrics()
                    .cmp(&a.has_synchronized_lyrics())
            })
            .then_with(|| {
                a.document
                    .title
                    .to_lowercase()
                    .cmp(&b.document.title.to_lowercase())
            })
            .then_with(|| a.document.source_name.cmp(&b.document.source_name))
    });
    results
}

/// Mirrors Swift `LyricsConfidenceScorer.score(query:document:genre:)` in `UniversalLyricsEngine.swift`.
pub fn score_confidence(
    query: &LyricsSearchQuery,
    document: &LyricDocument,
    genre: Option<&str>,
) -> LyricsConfidenceBreakdown {
    if let (Some(q_isrc), Some(d_isrc)) = (
        normalize_isrc(query.isrc.as_deref()),
        normalize_isrc(document.isrc.as_deref()),
    ) {
        if q_isrc == d_isrc {
            let bonus = match document.timing {
                LyricTiming::Word => 0.05,
                LyricTiming::Line => 0.02,
                LyricTiming::Plain => 0.0,
            };
            return LyricsConfidenceBreakdown {
                isrc_match: true,
                title_score: 1.0,
                artist_score: 0.30,
                album_score: 0.08,
                duration_score: 0.07,
                timing_bonus: bonus,
                total: 1.0,
            };
        }
    }

    let title = normalizer::strip_leading_artist(&document.title, &document.artist);
    let artist = &document.artist;
    let album = document.album.as_deref().unwrap_or("");

    let q_title = normalizer::normalize(&query.title);
    let q_clean_title = normalizer::normalize(&normalizer::clean_title(&query.title));
    let q_sub_title = normalizer::normalize(&normalizer::strip_subtitle(&query.title));
    let d_title = normalizer::normalize(&title);
    let d_clean_title = normalizer::normalize(&normalizer::clean_title(&title));
    let d_sub_title = normalizer::normalize(&normalizer::strip_subtitle(&title));

    let q_compact = normalizer::compact_key(&normalizer::strip_subtitle(&query.title));
    let d_compact = normalizer::compact_key(&normalizer::strip_subtitle(&title));
    let q_phonetic = normalizer::phonetic_compact_key(&normalizer::strip_subtitle(&query.title));
    let d_phonetic = normalizer::phonetic_compact_key(&normalizer::strip_subtitle(&title));

    let mut title_score = 0.0;
    if !q_title.is_empty() && !d_title.is_empty() {
        if q_title == d_title {
            title_score = 0.55;
        } else if !q_clean_title.is_empty()
            && (q_clean_title == d_clean_title || q_clean_title == d_title)
        {
            title_score = 0.50;
        } else if !q_sub_title.is_empty() && q_sub_title == d_sub_title {
            title_score = 0.48;
        } else if !q_compact.is_empty() && q_compact == d_compact {
            title_score = 0.47;
        } else if !q_phonetic.is_empty()
            && q_phonetic == d_phonetic
            && q_phonetic.chars().count() >= 4
        {
            title_score = 0.44;
        } else if !q_sub_title.is_empty()
            && !d_sub_title.is_empty()
            && (d_title.contains(&q_sub_title) || q_sub_title.contains(&d_title))
        {
            title_score = 0.34;
        } else {
            let lhs = if q_sub_title.is_empty() {
                &q_clean_title
            } else {
                &q_sub_title
            };
            let rhs = if d_sub_title.is_empty() {
                &d_clean_title
            } else {
                &d_sub_title
            };
            let overlap = token_overlap_min(lhs, rhs);
            let phonetic_overlap = token_overlap_min(
                &normalizer::phonetic_key(lhs),
                &normalizer::phonetic_key(rhs),
            );
            let best_overlap = overlap.max(phonetic_overlap);
            title_score = if best_overlap >= 0.6 {
                0.28 * best_overlap
            } else {
                0.0
            };
        }
    }

    let q_artist = normalizer::normalize(&query.artist);
    let q_primary = normalizer::normalize(&normalizer::primary_artist(&query.artist));
    let d_artist = normalizer::normalize(artist);
    let d_primary = normalizer::normalize(&normalizer::primary_artist(artist));

    let mut artist_score = 0.0;
    if !q_artist.is_empty() && !d_artist.is_empty() {
        let q_tokens = normalizer::normalized_artist_identity_tokens(&query.artist);
        let d_tokens = normalizer::normalized_artist_identity_tokens(artist);
        let overlap = if !q_tokens.is_empty() && !d_tokens.is_empty() {
            q_tokens.intersection(&d_tokens).count() as f64
                / q_tokens.len().min(d_tokens.len()) as f64
        } else {
            0.0
        };
        let q_artist_compact =
            normalizer::phonetic_compact_key(&normalizer::primary_artist(&query.artist));
        let d_artist_compact =
            normalizer::phonetic_compact_key(&normalizer::primary_artist(artist));
        let q_primary_tokens = normalizer::normalized_artist_identity_tokens(
            &normalizer::primary_artist(&query.artist),
        );
        let d_primary_tokens =
            normalizer::normalized_artist_identity_tokens(&normalizer::primary_artist(artist));
        let same_primary_tokens =
            !q_primary_tokens.is_empty() && q_primary_tokens == d_primary_tokens;

        if q_artist == d_artist {
            artist_score = 0.30;
        } else if same_primary_tokens
            || (!q_artist_compact.is_empty()
                && q_artist_compact == d_artist_compact
                && q_artist_compact.chars().count() >= 4)
        {
            artist_score = 0.28;
        } else if !q_primary.is_empty()
            && (q_primary == d_primary
                || d_artist.contains(&q_primary)
                || q_artist.contains(&d_primary))
        {
            artist_score = 0.25;
        } else if overlap >= 0.5 {
            artist_score = 0.24 * overlap;
        } else {
            artist_score = -0.48;
        }
    }

    let q_album = normalizer::normalize(&normalizer::clean_album(&query.album));
    let d_album = normalizer::normalize(&normalizer::clean_album(album));
    let mut album_score = 0.0;
    if !q_album.is_empty() && !d_album.is_empty() {
        if q_album == d_album {
            album_score = 0.08;
        } else if d_album.contains(&q_album) || q_album.contains(&d_album) {
            album_score = 0.05;
        }
    }

    let mut duration_score = 0.0;
    if let (Some(q_dur), Some(d_dur)) = (query.duration, document.duration) {
        if q_dur > 0.0 && d_dur > 0.0 {
            let diff = (q_dur - d_dur).abs();
            if diff <= 2.0 {
                duration_score = 0.07;
            } else if diff <= 6.0 {
                duration_score = 0.05;
            } else if diff <= 15.0 {
                duration_score = 0.02;
            } else if diff <= 30.0 {
                duration_score = -0.04;
            } else if diff > 45.0 {
                duration_score = -0.16;
            }
        }
    }

    let version_penalty =
        normalizer::version_mismatch_penalty(&query.title, &title, &query.album, genre);
    let timing_bonus = match document.timing {
        LyricTiming::Word => 0.06,
        LyricTiming::Line => 0.03,
        LyricTiming::Plain => 0.0,
    };

    let base = (title_score + artist_score + album_score + duration_score + version_penalty)
        .clamp(0.0, 1.0);
    let total = (base + if base >= 0.54 { timing_bonus } else { 0.0 }).min(1.0);

    LyricsConfidenceBreakdown {
        isrc_match: false,
        title_score,
        artist_score,
        album_score,
        duration_score,
        timing_bonus,
        total,
    }
}

fn metadata_confidence(track: &TrackIdentity, document: &LyricDocument) -> f64 {
    let mut score = 0.0;
    if let Some(album) = document.album.as_deref() {
        if !track.album.is_empty() {
            score += if normalize_query(album) == normalize_query(&track.album) {
                0.7
            } else {
                -0.25
            };
        }
    }
    if let Some(duration) = document.duration {
        let diff = (duration - track.duration).abs();
        if diff <= 2.0 {
            score += 0.3;
        } else if diff <= 6.0 {
            score += 0.15;
        } else if diff > 30.0 {
            score -= 0.2;
        }
    }
    score
}

fn token_overlap_left(left: &str, right: &str) -> f64 {
    let l: HashSet<&str> = left.split(' ').filter(|t| !t.is_empty()).collect();
    let r: HashSet<&str> = right.split(' ').filter(|t| !t.is_empty()).collect();
    if l.is_empty() {
        return 0.0;
    }
    l.intersection(&r).count() as f64 / l.len() as f64
}

fn token_overlap_min(left: &str, right: &str) -> f64 {
    let l: HashSet<&str> = left.split(' ').filter(|t| !t.is_empty()).collect();
    let r: HashSet<&str> = right.split(' ').filter(|t| !t.is_empty()).collect();
    if l.is_empty() || r.is_empty() {
        return 0.0;
    }
    l.intersection(&r).count() as f64 / l.len().min(r.len()) as f64
}
