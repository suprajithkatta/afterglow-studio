use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use unicode_general_category::{get_general_category, GeneralCategory};
use unicode_normalization::UnicodeNormalization;
use whatlang::Lang;

static WS_RUN_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s+").expect("valid whitespace regex"));

static CI_COLLAPSED_VOWELS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    vec![
        (Regex::new("(?i)aa").expect("valid"), "a"),
        (Regex::new("(?i)ee").expect("valid"), "i"),
        (Regex::new("(?i)oo").expect("valid"), "u"),
        (Regex::new("(?i)ii").expect("valid"), "i"),
        (Regex::new("(?i)uu").expect("valid"), "u"),
    ]
});

static CI_SHORT_VOWELS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    vec![
        (Regex::new("(?i)aa").expect("valid"), "a"),
        (Regex::new("(?i)ee").expect("valid"), "e"),
        (Regex::new("(?i)oo").expect("valid"), "o"),
        (Regex::new("(?i)th").expect("valid"), "t"),
        (Regex::new("(?i)dh").expect("valid"), "d"),
        (Regex::new("(?i)tt").expect("valid"), "t"),
    ]
});

const TELUGU_KEYWORDS: &[&str] = &["telugu", "tollywood", "hyderabad", "andhra", "telangana"];

const ROMANIZED_TELUGU_MARKERS: &[&str] = &[
    "vachi",
    "vacchi",
    "naatu",
    "natu",
    "bomma",
    "kaavaale",
    "kavale",
    "madathapetti",
    "seethakaalam",
    "samajavaragamana",
    "prema",
    "neetho",
    "ninnu",
    "naalo",
    "neelo",
    "nuvvu",
    "nenu",
    "undhi",
    "vundhi",
    "vundhe",
    "antava",
    "choodu",
    "soodu",
    "vellipomaakey",
    "gundello",
    "kalalu",
    "puvvu",
    "cheliya",
    "chaliya",
    "naari",
    "paata",
    "manasu",
    "kanulu",
    "aakasam",
    "varsham",
    "chandamama",
    "bujji",
    "pillaa",
    "pilla",
    "oka",
    "inkem",
    "entha",
    "manchi",
    "chiru",
    "neeve",
    "ayyo",
    "amma",
    "naanna",
    "anna",
    "thammudu",
    "akkuva",
    "chuttamalle",
    "devara",
    "srivalli",
    "butta",
    "oo",
    "ante",
    "nalo",
    "vegam",
    "vegamtho",
    "vayasu",
    "kanipeta",
    "kalam",
    "bamma",
    "thathama",
];

const KNOWN_TELUGU_ARTISTS: &[&str] = &[
    "keeravani",
    "thaman",
    "devi sri prasad",
    "sid sriram",
    "armaan malik",
    "manisharma",
    "mani sharma",
    "mickey j meyer",
    "ilayaraja",
    "ilaiyaraaja",
    "balasubrahmanyam",
    "spb",
    "chithra",
    "sunitha",
    "shreya ghoshal",
    "anurag kulkarni",
    "ram miriyala",
    "rahul sipligunj",
    "kaala bhairava",
    "yazin nizar",
    "karthik",
    "haricharan",
    "geetha madhuri",
    "mangli",
    "indravathi chauhan",
    "bheems ceciroleo",
    "hesam",
    "kalyan malik",
    "sricharan pakala",
    "vivek sagar",
    "ramajogayya sastry",
    "sirivennela",
    "chandrabose",
    "anantha sriram",
    "veturi",
    "bhaskarabhatla",
    "mathangi",
    "gopi sundar",
    "rp patnaik",
    "chakri",
    "koti",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum LyricScript {
    #[serde(rename = "Telugu")]
    Telugu,
    #[serde(rename = "Latin")]
    Latin,
    #[serde(rename = "Devanagari")]
    Devanagari,
    #[serde(rename = "Tamil")]
    Tamil,
    #[serde(rename = "Kannada")]
    Kannada,
    #[serde(rename = "Malayalam")]
    Malayalam,
    #[serde(rename = "CJK")]
    Cjk,
    #[serde(rename = "Hangul")]
    Hangul,
    #[serde(rename = "Mixed")]
    Mixed,
    #[serde(rename = "Unknown")]
    Unknown,
}

impl LyricScript {
    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Telugu => "Telugu",
            Self::Latin => "Latin",
            Self::Devanagari => "Devanagari",
            Self::Tamil => "Tamil",
            Self::Kannada => "Kannada",
            Self::Malayalam => "Malayalam",
            Self::Cjk => "CJK",
            Self::Hangul => "Hangul",
            Self::Mixed => "Mixed",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DetectedLanguage {
    Telugu,
    TeluguRomanized,
    English,
    Hindi,
    Tamil,
    Kannada,
    Malayalam,
    Japanese,
    Korean,
    Other(String),
    Unknown,
}

impl DetectedLanguage {
    pub fn display_label(&self) -> String {
        match self {
            Self::Telugu => "Telugu".to_string(),
            Self::TeluguRomanized => "Telugu (Romanized)".to_string(),
            Self::English => "English".to_string(),
            Self::Hindi => "Hindi".to_string(),
            Self::Tamil => "Tamil".to_string(),
            Self::Kannada => "Kannada".to_string(),
            Self::Malayalam => "Malayalam".to_string(),
            Self::Japanese => "Japanese".to_string(),
            Self::Korean => "Korean".to_string(),
            Self::Other(name) => name.clone(),
            Self::Unknown => "Unknown".to_string(),
        }
    }

    pub const fn is_telugu(&self) -> bool {
        matches!(self, Self::Telugu | Self::TeluguRomanized)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageDetectionResult {
    pub language: DetectedLanguage,
    pub script: LyricScript,
    pub telugu_ratio: f64,
    pub reason: String,
}

impl LanguageDetectionResult {
    pub fn label(&self) -> String {
        self.language.display_label()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScriptRatio {
    pub primary: LyricScript,
    pub telugu_ratio: f64,
    pub indic_ratio: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQueryVariant {
    pub kind: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub q: Option<String>,
}

impl SearchQueryVariant {
    pub fn dedupe_key(&self) -> String {
        if let Some(q) = &self.q {
            if !q.is_empty() {
                return format!("q={}", q.to_lowercase().trim());
            }
        }
        format!(
            "t={}|a={}|al={}",
            self.title.to_lowercase().trim(),
            self.artist.to_lowercase().trim(),
            self.album.to_lowercase().trim()
        )
    }

    pub fn display_string(&self) -> String {
        if let Some(q) = &self.q {
            if !q.is_empty() {
                return format!("q=\"{q}\"");
            }
        }
        let mut parts = Vec::new();
        if !self.title.is_empty() {
            parts.push(format!("title=\"{}\"", self.title));
        }
        if !self.artist.is_empty() {
            parts.push(format!("artist=\"{}\"", self.artist));
        }
        if !self.album.is_empty() {
            parts.push(format!("album=\"{}\"", self.album));
        }
        parts.join(" ")
    }
}

/// Pre-normalized query components supplied by callers (Subsystem 4's `TrackTextNormalizer`).
/// Keeps Subsystem 3 independent of Subsystem 4 with zero duplication or stubs.
#[derive(Debug, Clone, Default)]
pub struct QueryVariantInputs<'a> {
    pub raw_title: &'a str,
    pub raw_artist: &'a str,
    pub raw_album: &'a str,
    pub genre: Option<&'a str>,
    pub clean_title: &'a str,
    pub base_title: &'a str,
    pub primary_artist: &'a str,
    pub clean_album: &'a str,
    pub artist_variants: &'a [String],
}

/// Normalizes a string to Unicode NFC (`precomposedStringWithCanonicalMapping` in Swift).
pub fn to_nfc(input: &str) -> String {
    input.nfc().collect()
}

/// Mirrors Swift `LyricsLanguageDetector.containsTeluguScript(_:)`.
pub fn contains_telugu_script(text: &str) -> bool {
    text.chars()
        .any(|ch| (0x0C00..=0x0C7F).contains(&(ch as u32)))
}

/// Mirrors Swift `LyricsLanguageDetector.containsComplexIndicScript(_:)`
/// (Indic `0x0900..=0x0DFF`, Arabic `0x0600..=0x06FF`, Thai `0x0E00..=0x0E7F`).
pub fn contains_complex_indic_script(text: &str) -> bool {
    text.chars().any(|ch| {
        let v = ch as u32;
        (0x0900..=0x0DFF).contains(&v)
            || (0x0600..=0x06FF).contains(&v)
            || (0x0E00..=0x0E7F).contains(&v)
    })
}

/// Mirrors Swift `TeluguTypography.needsClusterSafeAnimation(_:)`.
pub fn needs_cluster_safe_animation(text: &str) -> bool {
    contains_complex_indic_script(text)
}

/// Mirrors Swift `TeluguTypography.displayCased(_:upper:)`.
/// Leaves complex Indic/Arabic/Thai text unchanged to protect conjuncts and shaping.
pub fn display_cased_if_safe(text: &str, upper: bool) -> String {
    if needs_cluster_safe_animation(text) {
        return text.to_string();
    }
    if upper {
        text.to_uppercase()
    } else {
        text.to_lowercase()
    }
}

fn is_unicode_punctuation_or_symbol(ch: char) -> bool {
    matches!(
        get_general_category(ch),
        GeneralCategory::ConnectorPunctuation
            | GeneralCategory::DashPunctuation
            | GeneralCategory::OpenPunctuation
            | GeneralCategory::ClosePunctuation
            | GeneralCategory::InitialPunctuation
            | GeneralCategory::FinalPunctuation
            | GeneralCategory::OtherPunctuation
            | GeneralCategory::MathSymbol
            | GeneralCategory::CurrencySymbol
            | GeneralCategory::ModifierSymbol
            | GeneralCategory::OtherSymbol
    )
}

/// Mirrors Swift `LyricsLanguageDetector.scriptRatio(in:)`.
pub fn script_ratio(text: &str) -> ScriptRatio {
    let mut counts: HashMap<LyricScript, usize> = HashMap::new();
    let mut total: usize = 0;

    for ch in text.chars() {
        let v = ch as u32;
        if v <= 0x20 || is_unicode_punctuation_or_symbol(ch) || (0x30..=0x39).contains(&v) {
            continue;
        }
        total += 1;
        if (0x0C00..=0x0C7F).contains(&v) {
            *counts.entry(LyricScript::Telugu).or_insert(0) += 1;
        } else if (0x0900..=0x097F).contains(&v) {
            *counts.entry(LyricScript::Devanagari).or_insert(0) += 1;
        } else if (0x0B80..=0x0BFF).contains(&v) {
            *counts.entry(LyricScript::Tamil).or_insert(0) += 1;
        } else if (0x0C80..=0x0CFF).contains(&v) {
            *counts.entry(LyricScript::Kannada).or_insert(0) += 1;
        } else if (0x0D00..=0x0D7F).contains(&v) {
            *counts.entry(LyricScript::Malayalam).or_insert(0) += 1;
        } else if (0xAC00..=0xD7AF).contains(&v)
            || (0x1100..=0x11FF).contains(&v)
            || (0x3130..=0x318F).contains(&v)
        {
            *counts.entry(LyricScript::Hangul).or_insert(0) += 1;
        } else if (0x3040..=0x30FF).contains(&v) || (0x4E00..=0x9FFF).contains(&v) {
            *counts.entry(LyricScript::Cjk).or_insert(0) += 1;
        } else if (0x0041..=0x024F).contains(&v) {
            *counts.entry(LyricScript::Latin).or_insert(0) += 1;
        }
    }

    if total == 0 {
        return ScriptRatio {
            primary: LyricScript::Unknown,
            telugu_ratio: 0.0,
            indic_ratio: 0.0,
        };
    }

    let telugu_count = *counts.get(&LyricScript::Telugu).unwrap_or(&0);
    let indic_count = telugu_count
        + *counts.get(&LyricScript::Devanagari).unwrap_or(&0)
        + *counts.get(&LyricScript::Tamil).unwrap_or(&0)
        + *counts.get(&LyricScript::Kannada).unwrap_or(&0)
        + *counts.get(&LyricScript::Malayalam).unwrap_or(&0);

    let telugu_ratio = telugu_count as f64 / total as f64;
    let indic_ratio = indic_count as f64 / total as f64;

    let mut sorted: Vec<(LyricScript, usize)> = counts.into_iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let primary = if let Some(top) = sorted.first() {
        let top_ratio = top.1 as f64 / total as f64;
        if sorted.len() > 1 && top_ratio < 0.78 && (sorted[1].1 as f64 / total as f64) > 0.16 {
            LyricScript::Mixed
        } else {
            top.0
        }
    } else {
        LyricScript::Unknown
    };

    ScriptRatio {
        primary,
        telugu_ratio,
        indic_ratio,
    }
}

/// Mirrors Swift `LyricsLanguageDetector.detect(title:artist:album:genre:lyricsText:)`.
///
/// Uses `whatlang` as the cross-platform replacement for Apple's `NLLanguageRecognizer`
/// on Latin-script fallback text (after all script, genre, marker, and artist checks).
pub fn detect_language(
    title: &str,
    artist: &str,
    album: &str,
    genre: Option<&str>,
    lyrics_text: Option<&str>,
) -> LanguageDetectionResult {
    if let Some(lyrics) = lyrics_text {
        if !lyrics.trim().is_empty() {
            let stats = script_ratio(lyrics);
            if stats.telugu_ratio >= 0.15 {
                return LanguageDetectionResult {
                    language: DetectedLanguage::Telugu,
                    script: stats.primary,
                    telugu_ratio: stats.telugu_ratio,
                    reason: format!(
                        "Telugu script detected in lyrics ({:.0}%)",
                        stats.telugu_ratio * 100.0
                    ),
                };
            }
            if let Some(lang) = language_for_non_telugu_script(stats.primary) {
                return LanguageDetectionResult {
                    language: lang,
                    script: stats.primary,
                    telugu_ratio: 0.0,
                    reason: format!("{} script detected in lyrics", stats.primary.raw_value()),
                };
            }
        }
    }

    let meta_combined = [title, artist, album]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let meta_stats = script_ratio(&meta_combined);
    if meta_stats.telugu_ratio >= 0.10 {
        return LanguageDetectionResult {
            language: DetectedLanguage::Telugu,
            script: meta_stats.primary,
            telugu_ratio: meta_stats.telugu_ratio,
            reason: "Telugu script detected in track metadata".to_string(),
        };
    }
    if let Some(lang) = language_for_non_telugu_script(meta_stats.primary) {
        return LanguageDetectionResult {
            language: lang,
            script: meta_stats.primary,
            telugu_ratio: 0.0,
            reason: format!("{} script in metadata", meta_stats.primary.raw_value()),
        };
    }

    let lower_genre = genre.unwrap_or("").to_lowercase();
    if TELUGU_KEYWORDS.iter().any(|kw| lower_genre.contains(kw)) {
        return LanguageDetectionResult {
            language: DetectedLanguage::TeluguRomanized,
            script: LyricScript::Latin,
            telugu_ratio: 0.0,
            reason: format!(
                "Genre metadata is {} with Romanized title",
                genre.unwrap_or("Telugu")
            ),
        };
    }

    let combined_lower = format!("{title} {artist} {album}").to_lowercase();
    let token_source = format!("{title} {}", lyrics_text.unwrap_or("")).to_lowercase();
    let words: HashSet<&str> = token_source
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let mut marker_hits: Vec<&str> = ROMANIZED_TELUGU_MARKERS
        .iter()
        .copied()
        .filter(|m| words.contains(m))
        .collect();
    marker_hits.sort_unstable();
    let artist_hit = KNOWN_TELUGU_ARTISTS
        .iter()
        .copied()
        .find(|a| combined_lower.contains(a));

    if marker_hits.len() >= 2 || (artist_hit.is_some() && !marker_hits.is_empty()) {
        let preview = marker_hits
            .iter()
            .take(3)
            .copied()
            .collect::<Vec<_>>()
            .join(", ");
        let reason = match artist_hit {
            Some(a) => format!("Romanized Telugu markers ({preview}) + artist ({a})"),
            None => format!("Romanized Telugu markers ({preview})"),
        };
        return LanguageDetectionResult {
            language: DetectedLanguage::TeluguRomanized,
            script: LyricScript::Latin,
            telugu_ratio: 0.0,
            reason,
        };
    }

    if let Some(a) = artist_hit {
        if lower_genre.contains("soundtrack")
            || lower_genre.contains("indian")
            || lower_genre.contains("film")
            || album
                .to_lowercase()
                .contains("original motion picture soundtrack")
        {
            return LanguageDetectionResult {
                language: DetectedLanguage::TeluguRomanized,
                script: LyricScript::Latin,
                telugu_ratio: 0.0,
                reason: format!("Soundtrack metadata + Telugu artist ({a})"),
            };
        }
    }

    let nl_text: String = match lyrics_text {
        Some(l) if !l.is_empty() => l.chars().take(500).collect(),
        _ => title.to_string(),
    };
    if !nl_text.trim().is_empty() {
        if let Some(info) = whatlang::detect(&nl_text) {
            let lang = info.lang();
            return match lang {
                Lang::Tel => LanguageDetectionResult {
                    language: DetectedLanguage::Telugu,
                    script: if meta_stats.primary == LyricScript::Unknown {
                        LyricScript::Latin
                    } else {
                        meta_stats.primary
                    },
                    telugu_ratio: meta_stats.telugu_ratio,
                    reason: "whatlang dominant language: Telugu".to_string(),
                },
                Lang::Eng => LanguageDetectionResult {
                    language: DetectedLanguage::English,
                    script: LyricScript::Latin,
                    telugu_ratio: 0.0,
                    reason: "whatlang dominant language: English".to_string(),
                },
                Lang::Hin => LanguageDetectionResult {
                    language: DetectedLanguage::Hindi,
                    script: meta_stats.primary,
                    telugu_ratio: 0.0,
                    reason: "whatlang dominant language: Hindi".to_string(),
                },
                Lang::Tam => LanguageDetectionResult {
                    language: DetectedLanguage::Tamil,
                    script: meta_stats.primary,
                    telugu_ratio: 0.0,
                    reason: "whatlang dominant language: Tamil".to_string(),
                },
                Lang::Kan => LanguageDetectionResult {
                    language: DetectedLanguage::Kannada,
                    script: meta_stats.primary,
                    telugu_ratio: 0.0,
                    reason: "whatlang dominant language: Kannada".to_string(),
                },
                Lang::Mal => LanguageDetectionResult {
                    language: DetectedLanguage::Malayalam,
                    script: meta_stats.primary,
                    telugu_ratio: 0.0,
                    reason: "whatlang dominant language: Malayalam".to_string(),
                },
                Lang::Jpn => LanguageDetectionResult {
                    language: DetectedLanguage::Japanese,
                    script: meta_stats.primary,
                    telugu_ratio: 0.0,
                    reason: "whatlang dominant language: Japanese".to_string(),
                },
                Lang::Kor => LanguageDetectionResult {
                    language: DetectedLanguage::Korean,
                    script: meta_stats.primary,
                    telugu_ratio: 0.0,
                    reason: "whatlang dominant language: Korean".to_string(),
                },
                other => LanguageDetectionResult {
                    language: DetectedLanguage::Other(other.eng_name().to_string()),
                    script: meta_stats.primary,
                    telugu_ratio: 0.0,
                    reason: format!("whatlang: {}", other.code()),
                },
            };
        }
    }

    LanguageDetectionResult {
        language: DetectedLanguage::Unknown,
        script: meta_stats.primary,
        telugu_ratio: 0.0,
        reason: "Insufficient metadata/text for language detection".to_string(),
    }
}

fn language_for_non_telugu_script(script: LyricScript) -> Option<DetectedLanguage> {
    match script {
        LyricScript::Devanagari => Some(DetectedLanguage::Hindi),
        LyricScript::Tamil => Some(DetectedLanguage::Tamil),
        LyricScript::Kannada => Some(DetectedLanguage::Kannada),
        LyricScript::Malayalam => Some(DetectedLanguage::Malayalam),
        LyricScript::Hangul => Some(DetectedLanguage::Korean),
        LyricScript::Cjk => Some(DetectedLanguage::Japanese),
        _ => None,
    }
}

const fn independent_vowel(cp: u32) -> Option<&'static str> {
    match cp {
        0x0C05 => Some("a"),
        0x0C06 => Some("aa"),
        0x0C07 => Some("i"),
        0x0C08 => Some("ee"),
        0x0C09 => Some("u"),
        0x0C0A => Some("oo"),
        0x0C0B => Some("ru"),
        0x0C0C => Some("lu"),
        0x0C0E => Some("e"),
        0x0C0F => Some("ee"),
        0x0C10 => Some("ai"),
        0x0C12 => Some("o"),
        0x0C13 => Some("oo"),
        0x0C14 => Some("au"),
        0x0C60 => Some("ru"),
        0x0C61 => Some("lu"),
        _ => None,
    }
}

const fn telugu_consonant(cp: u32) -> Option<&'static str> {
    match cp {
        0x0C15 => Some("k"),
        0x0C16 => Some("kh"),
        0x0C17 => Some("g"),
        0x0C18 => Some("gh"),
        0x0C19 => Some("ng"),
        0x0C1A => Some("ch"),
        0x0C1B => Some("chh"),
        0x0C1C => Some("j"),
        0x0C1D => Some("jh"),
        0x0C1E => Some("ny"),
        0x0C1F => Some("t"),
        0x0C20 => Some("th"),
        0x0C21 => Some("d"),
        0x0C22 => Some("dh"),
        0x0C23 => Some("n"),
        0x0C24 => Some("th"),
        0x0C25 => Some("th"),
        0x0C26 => Some("d"),
        0x0C27 => Some("dh"),
        0x0C28 => Some("n"),
        0x0C2A => Some("p"),
        0x0C2B => Some("ph"),
        0x0C2C => Some("b"),
        0x0C2D => Some("bh"),
        0x0C2E => Some("m"),
        0x0C2F => Some("y"),
        0x0C30 => Some("r"),
        0x0C31 => Some("r"),
        0x0C32 => Some("l"),
        0x0C33 => Some("l"),
        0x0C34 => Some("l"),
        0x0C35 => Some("v"),
        0x0C36 => Some("sh"),
        0x0C37 => Some("sh"),
        0x0C38 => Some("s"),
        0x0C39 => Some("h"),
        _ => None,
    }
}

const fn telugu_matra(cp: u32) -> Option<&'static str> {
    match cp {
        0x0C3E => Some("aa"),
        0x0C3F => Some("i"),
        0x0C40 => Some("ee"),
        0x0C41 => Some("u"),
        0x0C42 => Some("oo"),
        0x0C43 => Some("ru"),
        0x0C44 => Some("roo"),
        0x0C46 => Some("e"),
        0x0C47 => Some("ee"),
        0x0C48 => Some("ai"),
        0x0C4A => Some("o"),
        0x0C4B => Some("oo"),
        0x0C4C => Some("au"),
        0x0C62 => Some("lu"),
        0x0C63 => Some("loo"),
        _ => None,
    }
}

const fn telugu_sign(cp: u32) -> Option<&'static str> {
    match cp {
        0x0C01 => Some("n"),
        0x0C02 => Some("m"),
        0x0C03 => Some("h"),
        _ => None,
    }
}

const fn telugu_digit(cp: u32) -> Option<&'static str> {
    match cp {
        0x0C66 => Some("0"),
        0x0C67 => Some("1"),
        0x0C68 => Some("2"),
        0x0C69 => Some("3"),
        0x0C6A => Some("4"),
        0x0C6B => Some("5"),
        0x0C6C => Some("6"),
        0x0C6D => Some("7"),
        0x0C6E => Some("8"),
        0x0C6F => Some("9"),
        _ => None,
    }
}

const TELUGU_VIRAMA: u32 = 0x0C4D;

/// Mirrors Swift `TeluguTransliterator.transliterateToLatin(_:)`.
/// Preserves punctuation, spaces, numerals, and non-Telugu characters; collapses whitespace runs.
pub fn transliterate_telugu_to_latin(input: &str) -> String {
    let nfc = to_nfc(input);
    let chars: Vec<char> = nfc.chars().collect();
    let mut out = String::with_capacity(chars.len() * 2);
    let mut i = 0;

    while i < chars.len() {
        let v = chars[i] as u32;
        if let Some(consonant) = telugu_consonant(v) {
            out.push_str(consonant);
            if i + 1 < chars.len() {
                let next = chars[i + 1] as u32;
                if next == TELUGU_VIRAMA {
                    i += 2;
                    continue;
                } else if let Some(vowel) = telugu_matra(next) {
                    out.push_str(vowel);
                    i += 2;
                    continue;
                }
            }
            // Mirrors Swift's behavior: always appends inherent 'a' when not followed by virama/matra.
            out.push('a');
            i += 1;
        } else if let Some(vowel) = independent_vowel(v) {
            out.push_str(vowel);
            i += 1;
        } else if let Some(matra) = telugu_matra(v) {
            out.push_str(matra);
            i += 1;
        } else if let Some(sign) = telugu_sign(v) {
            if v == 0x0C02 && i + 1 < chars.len() {
                let next = chars[i + 1] as u32;
                if (0x0C15..=0x0C28).contains(&next) {
                    out.push('n');
                } else {
                    out.push_str(sign);
                }
            } else {
                out.push_str(sign);
            }
            i += 1;
        } else if let Some(digit) = telugu_digit(v) {
            out.push_str(digit);
            i += 1;
        } else if v == TELUGU_VIRAMA {
            i += 1;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }

    WS_RUN_REGEX.replace_all(&out, " ").trim().to_string()
}

/// Mirrors Swift `TeluguTransliterator.romanizedSpellingVariants(of:)`.
pub fn romanized_spelling_variants(input: &str) -> Vec<String> {
    let cleaned = input.trim();
    if cleaned.is_empty() {
        return Vec::new();
    }
    let mut variants = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(cleaned.to_lowercase());

    let mut add = |value: String| {
        let collapsed = WS_RUN_REGEX.replace_all(&value, " ").trim().to_string();
        if !collapsed.is_empty() && seen.insert(collapsed.to_lowercase()) {
            variants.push(collapsed);
        }
    };

    let words: Vec<&str> = cleaned.split(' ').filter(|w| !w.is_empty()).collect();
    if words.len() == 2 || words.len() == 3 {
        let joined = words.join("");
        if joined.chars().count() <= 28 {
            add(joined);
        }
    }

    let mut collapsed_vowels = cleaned.to_string();
    for (re, replacement) in CI_COLLAPSED_VOWELS.iter() {
        collapsed_vowels = re.replace_all(&collapsed_vowels, *replacement).into_owned();
    }
    add(collapsed_vowels.clone());

    let mut short_vowels = cleaned.to_string();
    for (re, replacement) in CI_SHORT_VOWELS.iter() {
        short_vowels = re.replace_all(&short_vowels, *replacement).into_owned();
    }
    add(short_vowels);

    if words.len() == 2 {
        add(collapsed_vowels.replace(' ', ""));
    }

    variants.truncate(4);
    variants
}

/// Applies Swift `TeluguTransliterator.phoneticKey(_:)` post-normalization rules.
/// Callers pass `TrackTextNormalizer::normalize` in Subsystem 4 (keeps Subsystem 3 decoupled).
pub fn phonetic_key_with(value: &str, normalize: impl Fn(&str) -> String) -> String {
    let base = if contains_telugu_script(value) {
        transliterate_telugu_to_latin(value)
    } else {
        value.to_string()
    };
    let mut s = normalize(&base);
    const REPLACEMENTS: &[(&str, &str)] = &[
        ("chh", "c"),
        ("cch", "c"),
        ("ch", "c"),
        ("kh", "k"),
        ("gh", "g"),
        ("jh", "j"),
        ("th", "t"),
        ("dh", "d"),
        ("ph", "p"),
        ("bh", "b"),
        ("sh", "s"),
        ("aa", "a"),
        ("ee", "i"),
        ("ii", "i"),
        ("oo", "u"),
        ("uu", "u"),
        ("ie", "i"),
        ("ei", "e"),
        ("ai", "e"),
        ("au", "o"),
        ("ou", "o"),
        ("w", "v"),
        ("z", "j"),
        ("q", "k"),
    ];
    for (from, to) in REPLACEMENTS {
        s = s.replace(from, to);
    }
    let mut deduped = String::with_capacity(s.len());
    let mut prev: Option<char> = None;
    for ch in s.chars() {
        if ch == ' ' {
            if prev != Some(' ') {
                deduped.push(ch);
            }
            prev = Some(ch);
            continue;
        }
        if prev != Some(ch) {
            deduped.push(ch);
            prev = Some(ch);
        }
    }
    deduped.trim().to_string()
}

/// Mirrors Swift `TeluguTransliterator.compactKey(_:)` parameterized on the normalizer.
pub fn compact_key_with(value: &str, normalize: impl Fn(&str) -> String) -> String {
    let base = if contains_telugu_script(value) {
        transliterate_telugu_to_latin(value)
    } else {
        value.to_string()
    };
    normalize(&base).replace(' ', "")
}

/// Mirrors Swift `TeluguTransliterator.phoneticCompactKey(_:)` parameterized on the normalizer.
pub fn phonetic_compact_key_with(value: &str, normalize: impl Fn(&str) -> String) -> String {
    phonetic_key_with(value, normalize).replace(' ', "")
}

/// Mirrors Swift `TeluguTransliterator.buildQueryVariants(for:genre:)`.
/// Pre-normalized title/artist/album fields are passed via `QueryVariantInputs` so
/// Subsystem 4's `TrackTextNormalizer` owns normalization without duplication.
pub fn build_query_variants(inputs: &QueryVariantInputs<'_>) -> Vec<SearchQueryVariant> {
    let mut variants = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut append = |variant: SearchQueryVariant| {
        let trimmed_title = variant.title.trim();
        let has_q = variant.q.as_deref().is_some_and(|q| !q.trim().is_empty());
        if trimmed_title.is_empty() && !has_q {
            return;
        }
        if seen.insert(variant.dedupe_key()) {
            variants.push(variant);
        }
    };

    let raw_title = to_nfc(inputs.raw_title);
    let raw_title = raw_title.trim();
    let raw_artist = to_nfc(inputs.raw_artist);
    let raw_artist = raw_artist.trim();
    let raw_album = to_nfc(inputs.raw_album);
    let raw_album = raw_album.trim();

    let clean_title = inputs.clean_title;
    let base_title = inputs.base_title;
    let primary_artist = inputs.primary_artist;
    let movie_album = inputs.clean_album;

    let title_has_telugu = contains_telugu_script(raw_title);
    let artist_has_telugu = contains_telugu_script(raw_artist);
    let detection = detect_language(raw_title, raw_artist, raw_album, inputs.genre, None);

    if !raw_title.is_empty() && !raw_artist.is_empty() {
        append(SearchQueryVariant {
            kind: if title_has_telugu {
                "Original Telugu title"
            } else {
                "Exact original"
            }
            .to_string(),
            title: raw_title.to_string(),
            artist: raw_artist.to_string(),
            album: raw_album.to_string(),
            q: None,
        });
    }
    if !clean_title.is_empty() && !primary_artist.is_empty() {
        append(SearchQueryVariant {
            kind: "Cleaned title + primary artist".to_string(),
            title: clean_title.to_string(),
            artist: primary_artist.to_string(),
            album: String::new(),
            q: None,
        });
    }
    if !base_title.is_empty() && !primary_artist.is_empty() {
        append(SearchQueryVariant {
            kind: "Base title + primary artist".to_string(),
            title: base_title.to_string(),
            artist: primary_artist.to_string(),
            album: String::new(),
            q: None,
        });
    }

    let translit_source_title = if base_title.is_empty() {
        clean_title
    } else {
        base_title
    };
    let translit_title = if title_has_telugu {
        transliterate_telugu_to_latin(translit_source_title)
    } else {
        String::new()
    };
    let translit_artist = if artist_has_telugu {
        transliterate_telugu_to_latin(if primary_artist.is_empty() {
            raw_artist
        } else {
            primary_artist
        })
    } else if primary_artist.is_empty() {
        raw_artist.to_string()
    } else {
        primary_artist.to_string()
    };

    if !translit_title.is_empty() {
        if !translit_artist.is_empty() {
            append(SearchQueryVariant {
                kind: "Transliterated title + artist".to_string(),
                title: translit_title.clone(),
                artist: translit_artist.clone(),
                album: String::new(),
                q: None,
            });
            append(SearchQueryVariant {
                kind: "Transliterated query".to_string(),
                title: String::new(),
                artist: String::new(),
                album: String::new(),
                q: Some(format!("{translit_title} {translit_artist}")),
            });
        }
        append(SearchQueryVariant {
            kind: "Transliterated title".to_string(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            q: Some(translit_title.clone()),
        });
        for alt in romanized_spelling_variants(&translit_title)
            .into_iter()
            .take(2)
        {
            append(SearchQueryVariant {
                kind: "Transliterated spelling".to_string(),
                title: String::new(),
                artist: String::new(),
                album: String::new(),
                q: Some(alt),
            });
        }
    }

    let search_title = if base_title.is_empty() {
        clean_title
    } else {
        base_title
    };
    let effective_artist = if primary_artist.is_empty() {
        raw_artist
    } else {
        primary_artist
    };
    let q_main = [search_title, effective_artist]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if !q_main.is_empty() {
        append(SearchQueryVariant {
            kind: "Artist + title query".to_string(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            q: Some(q_main),
        });
    }

    if !movie_album.is_empty() && !search_title.is_empty() {
        let album_lead = movie_album
            .split(' ')
            .filter(|w| !w.is_empty())
            .take(3)
            .collect::<Vec<_>>()
            .join(" ");
        let title_lead = search_title
            .split(' ')
            .filter(|w| !w.is_empty())
            .take(3)
            .collect::<Vec<_>>()
            .join(" ");
        append(SearchQueryVariant {
            kind: "Album + title".to_string(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            q: Some(format!("{album_lead} {title_lead}")),
        });
    }

    if !inputs.artist_variants.is_empty() && !search_title.is_empty() {
        for av in inputs.artist_variants.iter().skip(1).take(2) {
            append(SearchQueryVariant {
                kind: "Artist variant".to_string(),
                title: search_title.to_string(),
                artist: av.clone(),
                album: String::new(),
                q: None,
            });
        }
    }

    if !search_title.is_empty()
        && (detection.language.is_telugu()
            || title_has_telugu
            || !contains_telugu_script(search_title))
    {
        let spelling_variants = romanized_spelling_variants(search_title);
        if detection.language.is_telugu() {
            for alt in spelling_variants.into_iter().take(3) {
                append(SearchQueryVariant {
                    kind: "Compound / spelling variant".to_string(),
                    title: String::new(),
                    artist: String::new(),
                    album: String::new(),
                    q: Some(alt),
                });
            }
        } else if let Some(joined) = spelling_variants.first() {
            if !joined.contains(' ') && search_title.contains(' ') {
                append(SearchQueryVariant {
                    kind: "Compound variant".to_string(),
                    title: String::new(),
                    artist: String::new(),
                    album: String::new(),
                    q: Some(joined.clone()),
                });
            }
        }
    }

    if !search_title.is_empty() {
        append(SearchQueryVariant {
            kind: "Title only".to_string(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            q: Some(search_title.to_string()),
        });
    }

    variants.truncate(10);
    variants
}
