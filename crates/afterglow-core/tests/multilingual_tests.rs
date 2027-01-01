use std::collections::HashSet;

use afterglow_core::multilingual::{
    build_query_variants, compact_key_with, contains_complex_indic_script, contains_telugu_script,
    detect_language, display_cased_if_safe, needs_cluster_safe_animation,
    phonetic_compact_key_with, phonetic_key_with, romanized_spelling_variants, script_ratio,
    to_nfc, transliterate_telugu_to_latin, DetectedLanguage, LyricScript, QueryVariantInputs,
};

#[test]
fn language_detector_identifies_telugu_romanized_english_and_all_supported_scripts() {
    // Original Swift test cases from Tests/TestMain.swift
    let te_script = detect_language("నాటు నాటు", "రాహుల్ సిప్లిగంజ్", "RRR", None, None);
    assert_eq!(te_script.language, DetectedLanguage::Telugu);
    assert_eq!(te_script.script, LyricScript::Telugu);
    assert!(te_script.language.is_telugu());

    let te_roman = detect_language(
        "A Vachi B Pai",
        "M.M. Keeravani & Mathangi",
        "Chatrapathi (Original Motion Picture Soundtrack)",
        Some("Telugu"),
        None,
    );
    assert_eq!(te_roman.language, DetectedLanguage::TeluguRomanized);
    assert_eq!(te_roman.script, LyricScript::Latin);
    assert!(te_roman.language.is_telugu());

    let en = detect_language(
        "Shoot To Thrill",
        "AC/DC",
        "Back In Black",
        Some("Hard Rock"),
        Some("All you women who want a man of the street, don't know which way you wanna turn"),
    );
    assert_eq!(en.language, DetectedLanguage::English);
    assert!(!en.language.is_telugu());

    // Short title-only English check (explicitly observe whatlang behavior)
    let en_short = detect_language(
        "Shoot To Thrill",
        "AC/DC",
        "Back In Black",
        Some("Hard Rock"),
        None,
    );
    // Documented: short 3-word titles can differ between Apple NLLanguageRecognizer and whatlang
    assert!(matches!(
        en_short.language,
        DetectedLanguage::English | DetectedLanguage::Other(_) | DetectedLanguage::Unknown
    ));

    // All script-based supported languages
    assert_eq!(
        detect_language("केसरिया", "Arijit Singh", "", None, None).language,
        DetectedLanguage::Hindi
    );
    assert_eq!(
        detect_language("காதல்", "AR Rahman", "", None, None).language,
        DetectedLanguage::Tamil
    );
    assert_eq!(
        detect_language("ಬೊಂಬೆ", "Sonu Nigam", "", None, None).language,
        DetectedLanguage::Kannada
    );
    assert_eq!(
        detect_language("മലയാളം", "Yesudas", "", None, None).language,
        DetectedLanguage::Malayalam
    );
    assert_eq!(
        detect_language("하입보이", "NewJeans", "", None, None).language,
        DetectedLanguage::Korean
    );
    assert_eq!(
        detect_language("夜に駆ける", "YOASOBI", "", None, None).language,
        DetectedLanguage::Japanese
    );

    // Romanized Telugu via markers without Telugu genre
    let by_markers = detect_language("Nuvvu Nenu Prema", "Unknown", "", None, None);
    assert_eq!(by_markers.language, DetectedLanguage::TeluguRomanized);

    // Romanized Telugu via soundtrack + known Telugu artist (no marker word)
    let by_artist_ost = detect_language(
        "Theme Track",
        "Devi Sri Prasad",
        "Original Motion Picture Soundtrack",
        None,
        None,
    );
    assert_eq!(by_artist_ost.language, DetectedLanguage::TeluguRomanized);

    // Lyrics text takes priority over metadata
    let lyrics_override = detect_language(
        "English Title",
        "Artist",
        "",
        None,
        Some("పొలంగట్టు దుమ్ములోన ప్రేమ"),
    );
    assert_eq!(lyrics_override.language, DetectedLanguage::Telugu);
    assert!(lyrics_override.telugu_ratio >= 0.15);

    // Empty / whitespace / punctuation-only
    let empty = detect_language("", "", "", None, None);
    assert_eq!(empty.language, DetectedLanguage::Unknown);
    assert_eq!(empty.script, LyricScript::Unknown);
    let ws = detect_language("   ", " \t ", "", Some(""), Some(" • — 123 "));
    assert_eq!(ws.language, DetectedLanguage::Unknown);
    assert_eq!(ws.script, LyricScript::Unknown);
}

#[test]
fn script_ratio_handles_boundaries_mixed_scripts_and_punctuation() {
    let empty = script_ratio("  • — () 12345 ! ");
    assert_eq!(empty.primary, LyricScript::Unknown);
    assert_eq!(empty.telugu_ratio, 0.0);
    assert_eq!(empty.indic_ratio, 0.0);

    let telugu = script_ratio("నాటు నాటు • 2022!");
    assert_eq!(telugu.primary, LyricScript::Telugu);
    assert!((telugu.telugu_ratio - 1.0).abs() < 1e-9);
    assert!((telugu.indic_ratio - 1.0).abs() < 1e-9);

    // Mixed script: 5 Telugu chars + 5 Latin chars => 50/50 => top_ratio < 0.78 & second > 0.16 => Mixed
    let mixed = script_ratio("తెలుగ abcde");
    assert_eq!(mixed.primary, LyricScript::Mixed);
    assert!((mixed.telugu_ratio - 0.5).abs() < 1e-9);
    assert!((mixed.indic_ratio - 0.5).abs() < 1e-9);

    // Dominant script: 8 Latin + 2 Telugu => top_ratio 0.80 >= 0.78 => Latin (not Mixed)
    let latin_dom = script_ratio("abcdefgh తె");
    assert_eq!(latin_dom.primary, LyricScript::Latin);
    assert!((latin_dom.telugu_ratio - 0.2).abs() < 1e-9);

    assert!(contains_telugu_script("నాటు"));
    assert!(!contains_telugu_script("Hello"));
    assert!(contains_complex_indic_script("నాటు"));
    assert!(contains_complex_indic_script("केसरिया"));
    assert!(contains_complex_indic_script("مرحبا")); // Arabic
    assert!(contains_complex_indic_script("สวัสดี")); // Thai
    assert!(!contains_complex_indic_script("Hello World"));
}

#[test]
fn nfc_and_cluster_safe_helpers_preserve_conjuncts_and_combining_marks() {
    let telugu = "పొలంగట్టు దుమ్ములోన ప్రేమ క్షమ స్త్రీ సామజవరగమన";
    assert_eq!(to_nfc(telugu), telugu);
    assert!(needs_cluster_safe_animation("నాటు నాటు"));
    assert!(!needs_cluster_safe_animation("Hello World"));
    assert_eq!(display_cased_if_safe("తెలుగు ప్రేమ", true), "తెలుగు ప్రేమ");
    assert_eq!(display_cased_if_safe("తెలుగు ప్రేమ", false), "తెలుగు ప్రేమ");
    assert_eq!(display_cased_if_safe("Hello", true), "HELLO");
    assert_eq!(display_cased_if_safe("Hello", false), "hello");

    // Decomposed Latin NFD ("e" + U+0301) composes to NFC ("é" U+00E9)
    let nfd = "cafe\u{0301}";
    let nfc = to_nfc(nfd);
    assert_eq!(nfc, "café");
    assert_ne!(nfd.chars().count(), nfc.chars().count());
    assert_eq!(nfc.chars().count(), 4);
}

#[test]
fn telugu_transliteration_covers_vowels_conjuncts_signs_digits_and_punctuation() {
    // Original Swift assertion: transliterated "నాటు నాటు" non-empty and contains 'n' and 't'
    let naatu = transliterate_telugu_to_latin("నాటు నాటు");
    assert!(!naatu.is_empty());
    assert!(naatu.to_lowercase().contains('n'));
    assert!(naatu.to_lowercase().contains('t'));
    assert_eq!(naatu, "naatu naatu");

    // Independent vowels, matras, conjuncts (virama), visarga, digits
    assert_eq!(
        transliterate_telugu_to_latin("అ ఆ ఇ ఈ ఉ ఊ ఎ ఏ ఐ ఒ ఓ ఔ"),
        "a aa i ee u oo e ee ai o oo au"
    );
    assert_eq!(transliterate_telugu_to_latin("ప్రేమ"), "preema");
    assert_eq!(transliterate_telugu_to_latin("క్షమ"), "kshama");
    assert_eq!(transliterate_telugu_to_latin("స్త్రీ"), "sthree");
    // Anusvara before 0x0C15..=0x0C28 (e.g., గ 0x0C17) -> 'n'; before non-velar (e.g., మ/end) -> 'm'
    assert_eq!(transliterate_telugu_to_latin("పొలంగట్టు"), "polangattu");
    assert_eq!(transliterate_telugu_to_latin("అహం"), "aham");
    assert_eq!(transliterate_telugu_to_latin("అః"), "ah");
    // Telugu digits 0-9 -> ASCII 0-9
    assert_eq!(transliterate_telugu_to_latin("౦౧౨౩౪౫౬౭౮౯"), "0123456789");
    // Mixed Telugu/Latin + punctuation/spaces/numerals preserved
    assert_eq!(
        transliterate_telugu_to_latin("నాటు   (Remix 2026)!"),
        "naatu (Remix 2026)!"
    );
    // Empty / whitespace
    assert_eq!(transliterate_telugu_to_latin(""), "");
    assert_eq!(transliterate_telugu_to_latin("   \t  "), "");
}

#[test]
fn romanized_spelling_and_phonetic_key_helpers_match_swift_rules() {
    let butta = romanized_spelling_variants("Butta Bomma");
    assert!(butta.iter().any(|v| v.eq_ignore_ascii_case("buttabomma")));
    assert!(butta.len() <= 4);
    assert!(romanized_spelling_variants("   ").is_empty());

    // Long 3-word title (> 28 chars): skips Step 1 join, and Step 4 only runs for 2-word titles
    let long3 = romanized_spelling_variants("supercalifragilistic expialidocious forever");
    assert!(!long3
        .iter()
        .any(|v| v.eq_ignore_ascii_case("supercalifragilisticexpialidociousforever")));

    // 2-word title: Step 4 adds collapsed-vowel joined form even when length > 28 (matches Swift)
    let long2 = romanized_spelling_variants("supercalifragilistic expialidocious");
    assert!(long2
        .iter()
        .any(|v| v.eq_ignore_ascii_case("supercalifragilisticexpialidocious")));

    // Parameterized key helpers with a minimal test normalizer (lowercase + strip non-alnum)
    let simple_norm = |s: &str| {
        s.to_lowercase()
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { ' ' })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(compact_key_with("Butta Bomma", simple_norm), "buttabomma");
    assert_eq!(compact_key_with("నాటు నాటు", simple_norm), "naatunaatu");
    assert_eq!(
        phonetic_key_with("Seethakaalam", simple_norm),
        phonetic_key_with("Sithakalam", simple_norm)
    );
    assert_eq!(
        phonetic_compact_key_with("Chuttamalle", simple_norm),
        phonetic_compact_key_with("Chutamale", simple_norm)
    );
}

#[test]
fn build_query_variants_preserves_ordering_dedupe_and_cap() {
    // Telugu-script title mirrors Tests/TestMain.swift check
    let artist_vars = vec!["Rahul Sipligunj".to_string()];
    let vars = build_query_variants(&QueryVariantInputs {
        raw_title: "నాటు నాటు",
        raw_artist: "Rahul Sipligunj",
        raw_album: "RRR (Original Motion Picture Soundtrack)",
        genre: Some("Telugu"),
        clean_title: "నాటు నాటు",
        base_title: "నాటు నాటు",
        primary_artist: "Rahul Sipligunj",
        clean_album: "RRR",
        artist_variants: &artist_vars,
    });
    assert!(!vars.is_empty());
    assert!(vars.len() <= 10);
    assert_eq!(vars[0].kind, "Original Telugu title");
    assert!(vars.iter().any(|v| v.kind.contains("Transliterated")));
    let keys: HashSet<_> = vars.iter().map(|v| v.dedupe_key()).collect();
    assert_eq!(keys.len(), vars.len());

    // Romanized Telugu title produces compound spelling ("buttabomma")
    let butta_artist_vars = vec!["Armaan Malik".to_string()];
    let butta_vars = build_query_variants(&QueryVariantInputs {
        raw_title: "Butta Bomma",
        raw_artist: "Armaan Malik",
        raw_album: "Ala Vaikunthapurramuloo",
        genre: Some("Telugu"),
        clean_title: "Butta Bomma",
        base_title: "Butta Bomma",
        primary_artist: "Armaan Malik",
        clean_album: "Ala Vaikunthapurramuloo",
        artist_variants: &butta_artist_vars,
    });
    assert!(butta_vars.iter().any(|v| v
        .q
        .as_deref()
        .is_some_and(|q| q.eq_ignore_ascii_case("buttabomma"))));
    let butta_keys: HashSet<_> = butta_vars.iter().map(|v| v.dedupe_key()).collect();
    assert_eq!(butta_keys.len(), butta_vars.len());
    assert!(butta_vars.len() <= 10);

    // Mixed Telugu title + English artist + alternate artist variants
    let multi_artists = vec![
        "S. S. Thaman".to_string(),
        "SS Thaman".to_string(),
        "Thaman S".to_string(),
    ];
    let mixed_vars = build_query_variants(&QueryVariantInputs {
        raw_title: "ప్రేమ Song",
        raw_artist: "S. S. Thaman",
        raw_album: "OST",
        genre: Some("Telugu"),
        clean_title: "ప్రేమ Song",
        base_title: "ప్రేమ Song",
        primary_artist: "S. S. Thaman",
        clean_album: "OST",
        artist_variants: &multi_artists,
    });
    assert!(mixed_vars.len() <= 10);
    assert!(mixed_vars
        .iter()
        .any(|v| v.kind == "Transliterated title + artist"));
    assert_eq!(
        mixed_vars
            .iter()
            .map(|v| v.dedupe_key())
            .collect::<HashSet<_>>()
            .len(),
        mixed_vars.len()
    );

    // Display string format matches Swift SearchQueryVariant.displayString
    assert_eq!(
        mixed_vars[0].display_string(),
        "title=\"ప్రేమ Song\" artist=\"S. S. Thaman\" album=\"OST\""
    );

    // Empty inputs yield empty variants
    assert!(build_query_variants(&QueryVariantInputs::default()).is_empty());
}
