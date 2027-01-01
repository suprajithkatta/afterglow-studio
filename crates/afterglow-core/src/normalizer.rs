use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use unicode_general_category::{get_general_category, GeneralCategory};
use unicode_normalization::UnicodeNormalization;

use crate::multilingual::{
    build_query_variants, compact_key_with, phonetic_compact_key_with, phonetic_key_with, to_nfc,
    QueryVariantInputs, SearchQueryVariant,
};

static VERSION_NOISE_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    vec![
        Regex::new(r"(?i)\s*\([^)]*(?:remaster(?:ed)?|remix|radio edit|edit|version|live|acoustic|mono|stereo|deluxe|bonus|feat\.?|ft\.?|featuring|explicit|clean|anniversary|mix|demo|session|original|official|audio|video|from\s|motion picture|soundtrack|instrumental|karaoke|sped up|slowed|reverb)[^)]*\)").expect("valid noise paren regex"),
        Regex::new(r"(?i)\s*\[[^\]]*(?:remaster(?:ed)?|remix|radio edit|edit|version|live|acoustic|mono|stereo|deluxe|bonus|feat\.?|ft\.?|featuring|explicit|clean|anniversary|mix|demo|session|original|official|audio|video|from\s|motion picture|soundtrack|instrumental|karaoke|sped up|slowed|reverb)[^\]]*\]").expect("valid noise bracket regex"),
    ]
});

static TRAILING_DASH_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s+-\s+(?:\d{4}\s+)?(?:remaster(?:ed)?|single|live|acoustic|radio edit|edit|mix|version|bonus|mono|stereo|deluxe|extended|instrumental|from\s|original|anniversary|demo|session).*$").expect("valid trailing dash regex")
});

static ALBUM_NOISE_PAREN_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s*\((?:original|motion picture|ost|soundtrack|telugu|tamil|hindi|from\s)[^)]*\)",
    )
    .expect("valid album paren regex")
});

static ALBUM_NOISE_BRACKET_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s*\[(?:original|motion picture|ost|soundtrack|telugu|tamil|hindi|from\s)[^\]]*\]",
    )
    .expect("valid album bracket regex")
});

static ALBUM_SUFFIX_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s+(?:original motion picture soundtrack|soundtrack|ost)$")
        .expect("valid album suffix regex")
});

static FEAT_SUFFIX_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s+(?:feat\.?|ft\.?|featuring)\s+.*$").expect("valid feat suffix regex")
});

static PRIMARY_ARTIST_FEAT_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*(?:feat\.?|ft\.?|featuring)\s+.*$").expect("valid primary feat regex")
});

static PAREN_ANY_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*\([^)]*\)").expect("valid paren regex"));

static BRACKET_ANY_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*\[[^\]]*\]").expect("valid bracket regex"));

static COMPACT_INITIALS_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b([A-Za-z])\.\s+([A-Za-z])\.").expect("valid compact initials regex")
});

static ARTIST_CONNECTOR_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:feat|ft|featuring|with|and)\b").expect("valid artist connector regex")
});

static WS_RUN_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s+").expect("valid whitespace regex"));

const VERSION_KEYWORDS: &[&str] = &[
    "live",
    "remix",
    "acoustic",
    "instrumental",
    "karaoke",
    "sped",
    "slowed",
    "reverb",
    "cover",
    "tribute",
    "8d",
    "nightcore",
    "demo",
    "unplugged",
    "orchestral",
];

const DUB_LANGUAGE_KEYWORDS: &[&str] = &[
    "hindi",
    "tamil",
    "kannada",
    "malayalam",
    "bengali",
    "punjabi",
    "marathi",
    "english",
];

fn is_unicode_letter(ch: char) -> bool {
    matches!(
        get_general_category(ch),
        GeneralCategory::UppercaseLetter
            | GeneralCategory::LowercaseLetter
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::OtherLetter
    )
}

fn is_unicode_decimal_digit(ch: char) -> bool {
    get_general_category(ch) == GeneralCategory::DecimalNumber
}

fn is_unicode_non_base(ch: char) -> bool {
    matches!(
        get_general_category(ch),
        GeneralCategory::NonspacingMark
            | GeneralCategory::SpacingMark
            | GeneralCategory::EnclosingMark
    )
}

/// Mirrors Swift `TrackTextNormalizer.normalize(_:)`.
/// Preserves Indic (`0x0900..=0x0DFF`), Hangul, CJK, and combining marks while folding
/// Latin diacritics (`<= 0x024F`) to ASCII alphanumerics.
pub fn normalize(value: &str) -> String {
    let lower = to_nfc(value).to_lowercase();
    let mut output = String::with_capacity(lower.len());
    let mut last_was_space = true;

    for ch in lower.chars() {
        let v = ch as u32;
        if v < 128 {
            if ch.is_ascii_alphanumeric() {
                output.push(ch);
                last_was_space = false;
            } else if !last_was_space {
                output.push(' ');
                last_was_space = true;
            }
        } else if (0x0900..=0x0DFF).contains(&v)
            || is_unicode_letter(ch)
            || is_unicode_decimal_digit(ch)
            || is_unicode_non_base(ch)
        {
            if v <= 0x024F {
                for f in ch.nfd() {
                    if !is_unicode_non_base(f) && f.is_alphanumeric() {
                        output.push(f);
                        last_was_space = false;
                    }
                }
            } else {
                output.push(ch);
                last_was_space = false;
            }
        } else if !last_was_space {
            output.push(' ');
            last_was_space = true;
        }
    }

    output.trim().to_string()
}

/// Mirrors Swift `LyricDocument.identityKey(artist:title:)`.
pub fn identity_key(artist: &str, title: &str) -> String {
    format!("{}|{}", normalize(artist), normalize(title))
}

/// Mirrors Swift `TrackTextNormalizer.cleanAlbum(_:)`.
pub fn clean_album(album: &str) -> String {
    let mut result = to_nfc(album);
    for re in VERSION_NOISE_PATTERNS.iter() {
        result = re.replace_all(&result, "").into_owned();
    }
    result = ALBUM_NOISE_PAREN_REGEX
        .replace_all(&result, "")
        .into_owned();
    result = ALBUM_NOISE_BRACKET_REGEX
        .replace_all(&result, "")
        .into_owned();
    result = ALBUM_SUFFIX_REGEX.replace_all(&result, "").into_owned();
    result = WS_RUN_REGEX.replace_all(&result, " ").into_owned();
    result.trim().to_string()
}

/// Mirrors Swift `TrackTextNormalizer.primaryArtist(_:)`.
pub fn primary_artist(artist: &str) -> String {
    let stripped = PRIMARY_ARTIST_FEAT_REGEX.replace_all(artist, "");
    let stripped = PAREN_ANY_REGEX.replace_all(&stripped, "");
    let stripped = stripped.as_ref();
    const SEPARATORS: &[&str] = &[", ", " & ", " x ", " X ", "; ", " / ", " with "];
    for sep in SEPARATORS {
        if let Some(pos) = stripped.find(sep) {
            let first = stripped[..pos].trim();
            if !first.is_empty() {
                return first.to_string();
            }
        }
    }
    stripped.trim().to_string()
}

/// Mirrors Swift `TrackTextNormalizer.artistVariants(_:)`.
pub fn artist_variants(artist: &str) -> Vec<String> {
    let mut list = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |value: &str| {
        let collapsed = WS_RUN_REGEX.replace_all(value, " ");
        let trimmed = collapsed.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_lowercase()) {
            list.push(trimmed.to_string());
        }
    };

    let primary = primary_artist(artist);
    add(artist);
    add(&primary);
    let compact_initials = COMPACT_INITIALS_REGEX.replace_all(&primary, "$1$2");
    add(&compact_initials);
    let no_dots = primary.replace('.', " ");
    add(&no_dots);

    let tokens: Vec<&str> = no_dots.split(' ').filter(|t| !t.is_empty()).collect();
    if tokens.len() >= 2 {
        let initials: Vec<&str> = tokens
            .iter()
            .copied()
            .filter(|t| t.chars().count() == 1)
            .collect();
        let surnames: Vec<&str> = tokens
            .iter()
            .copied()
            .filter(|t| t.chars().count() > 1)
            .collect();
        if !initials.is_empty() && !surnames.is_empty() {
            let mut reordered = surnames.clone();
            reordered.extend(initials);
            add(&reordered.join(" "));
            add(&surnames.join(" "));
        }
    }
    list
}

/// Mirrors Swift `TrackTextNormalizer.normalizedArtistIdentityTokens(_:)`.
pub fn normalized_artist_identity_tokens(artist: &str) -> HashSet<String> {
    let expanded = normalize(&ARTIST_CONNECTOR_REGEX.replace_all(artist, " "));
    let mut tokens = HashSet::new();
    for token in expanded.split(' ').filter(|t| !t.is_empty()) {
        if token.chars().count() == 1 {
            tokens.insert(token.to_string());
        } else if token.len() == 2 && token.chars().all(|c| c.is_ascii_alphabetic()) {
            tokens.insert(token.to_string());
            for ch in token.chars() {
                tokens.insert(ch.to_string());
            }
        } else {
            tokens.insert(token.to_string());
        }
    }
    tokens
}

/// Mirrors Swift `TrackTextNormalizer.artistTokens(_:)`.
pub fn artist_tokens(artist: &str) -> HashSet<String> {
    normalize(&ARTIST_CONNECTOR_REGEX.replace_all(artist, " "))
        .split(' ')
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}

/// Mirrors Swift `TrackTextNormalizer.cleanTitle(_:)`.
pub fn clean_title(title: &str) -> String {
    let mut result = title.to_string();
    for re in VERSION_NOISE_PATTERNS.iter() {
        result = re.replace_all(&result, "").into_owned();
    }
    result = TRAILING_DASH_REGEX.replace_all(&result, "").into_owned();
    result = FEAT_SUFFIX_REGEX.replace_all(&result, "").into_owned();
    result = WS_RUN_REGEX.replace_all(&result, " ").into_owned();
    result.trim().to_string()
}

/// Mirrors Swift `TrackTextNormalizer.stripSubtitle(_:)`.
pub fn strip_subtitle(title: &str) -> String {
    let cleaned = clean_title(title);
    let no_paren = PAREN_ANY_REGEX.replace_all(&cleaned, "");
    let no_bracket = BRACKET_ANY_REGEX.replace_all(&no_paren, "");
    no_bracket.trim().to_string()
}

/// Mirrors Swift `TrackTextNormalizer.stripLeadingArtist(_:artist:)`.
pub fn strip_leading_artist(candidate_title: &str, artist: &str) -> String {
    let norm_artist = normalize(&primary_artist(artist));
    if norm_artist.is_empty() {
        return candidate_title.to_string();
    }
    const SEPARATORS: &[&str] = &[" - ", " – ", " — "];
    for sep in SEPARATORS {
        if let Some(pos) = candidate_title.find(sep) {
            let prefix = normalize(&candidate_title[..pos]);
            if prefix == norm_artist
                || (!prefix.is_empty()
                    && (prefix.contains(&norm_artist) || norm_artist.contains(&prefix)))
            {
                let rest = candidate_title[pos + sep.len()..].trim();
                if !rest.is_empty() {
                    return rest.to_string();
                }
            }
        }
    }
    candidate_title.to_string()
}

/// Mirrors Swift `TrackTextNormalizer.versionMismatchPenalty(...)`.
pub fn version_mismatch_penalty(
    query_title: &str,
    candidate_title: &str,
    query_album: &str,
    query_genre: Option<&str>,
) -> f64 {
    let norm_q = normalize(query_title);
    let norm_c = normalize(candidate_title);
    let q_tokens: HashSet<&str> = norm_q.split(' ').filter(|t| !t.is_empty()).collect();
    let c_tokens: HashSet<&str> = norm_c.split(' ').filter(|t| !t.is_empty()).collect();

    let version_set: HashSet<&str> = VERSION_KEYWORDS.iter().copied().collect();
    let q_versions: HashSet<&str> = q_tokens.intersection(&version_set).copied().collect();
    let c_versions: HashSet<&str> = c_tokens.intersection(&version_set).copied().collect();

    let mut penalty = 0.0;
    if q_versions != c_versions {
        let extra: HashSet<&str> = c_versions.difference(&q_versions).copied().collect();
        let missing: HashSet<&str> = q_versions.difference(&c_versions).copied().collect();
        if !extra.is_empty() {
            const HEAVY: &[&str] = &[
                "karaoke",
                "tribute",
                "cover",
                "instrumental",
                "8d",
                "nightcore",
                "sped",
                "slowed",
            ];
            if HEAVY.iter().any(|k| extra.contains(k)) {
                penalty -= 0.35;
            } else {
                penalty -= 0.18;
            }
        } else if !missing.is_empty() {
            penalty -= 0.10;
        }
    }

    let q_context_raw = format!("{query_title} {query_album} {}", query_genre.unwrap_or(""));
    let norm_q_context = normalize(&q_context_raw);
    let q_context: HashSet<&str> = norm_q_context
        .split(' ')
        .filter(|t| !t.is_empty())
        .collect();
    let dub_set: HashSet<&str> = DUB_LANGUAGE_KEYWORDS.iter().copied().collect();
    let c_dubs: HashSet<&str> = c_tokens.intersection(&dub_set).copied().collect();
    let q_dubs: HashSet<&str> = q_context.intersection(&dub_set).copied().collect();

    if !c_dubs.is_empty() && c_dubs.is_disjoint(&q_dubs) {
        if !q_dubs.is_empty() || query_genre.is_some_and(|g| g.to_lowercase().contains("telugu")) {
            penalty -= 0.42;
        } else {
            penalty -= 0.28;
        }
    }

    penalty
}

/// Wires Subsystem 3 `phonetic_key_with` to the real `TrackTextNormalizer::normalize`.
pub fn phonetic_key(value: &str) -> String {
    phonetic_key_with(value, normalize)
}

/// Wires Subsystem 3 `compact_key_with` to the real `TrackTextNormalizer::normalize`.
pub fn compact_key(value: &str) -> String {
    compact_key_with(value, normalize)
}

/// Wires Subsystem 3 `phonetic_compact_key_with` to the real `TrackTextNormalizer::normalize`.
pub fn phonetic_compact_key(value: &str) -> String {
    phonetic_compact_key_with(value, normalize)
}

/// Wires Subsystem 3 `build_query_variants` to the real `TrackTextNormalizer` helpers.
pub fn query_variants(
    title: &str,
    artist: &str,
    album: &str,
    genre: Option<&str>,
) -> Vec<SearchQueryVariant> {
    let raw_title = to_nfc(title);
    let raw_artist = to_nfc(artist);
    let raw_album = to_nfc(album);
    let cleaned_title = clean_title(raw_title.trim());
    let base_title = strip_subtitle(raw_title.trim());
    let primary = primary_artist(raw_artist.trim());
    let cleaned_album = clean_album(raw_album.trim());
    let variants = artist_variants(raw_artist.trim());

    build_query_variants(&QueryVariantInputs {
        raw_title: &raw_title,
        raw_artist: &raw_artist,
        raw_album: &raw_album,
        genre,
        clean_title: &cleaned_title,
        base_title: &base_title,
        primary_artist: &primary,
        clean_album: &cleaned_album,
        artist_variants: &variants,
    })
}
