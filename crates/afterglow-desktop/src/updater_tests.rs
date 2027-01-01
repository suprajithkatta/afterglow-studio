//! Offline policy regressions for the installed Windows updater.
//! This module never constructs an HTTP client, accesses Credential Manager,
//! reads production keys, launches an installer, or contacts a live endpoint.

use crate::updater::{
    asset_url, eligibility, manifest_candidate, manifest_url, redirect_allowed, stable_version,
    DisabledReason, RequestKind, MAX_MANIFEST_BYTES,
};
use reqwest::Url;
use semver::Version;
use serde_json::{json, Value};

const TARGET: &str = "windows-x86_64-nsis";

fn version(major: u64, minor: u64, patch: u64) -> Version {
    Version::new(major, minor, patch)
}

fn manifest(version_text: &str, url: &str, signature: &str) -> Value {
    json!({
        "version": version_text,
        "platforms": {
            (TARGET): {
                "url": url,
                "signature": signature
            }
        }
    })
}

fn bytes(manifest: &Value) -> Vec<u8> {
    serde_json::to_vec(manifest).expect("test fixture serializes")
}

#[test]
fn updater_is_disabled_before_network_when_any_eligibility_gate_fails() {
    assert_eq!(
        eligibility(true, false, true, true, true),
        Some(DisabledReason::Qa)
    );
    assert_eq!(
        eligibility(false, true, true, true, true),
        Some(DisabledReason::Offline)
    );
    assert_eq!(
        eligibility(false, false, false, true, true),
        Some(DisabledReason::Unconfigured)
    );
    assert_eq!(
        eligibility(false, false, true, false, true),
        Some(DisabledReason::Portable)
    );
    assert_eq!(
        eligibility(false, false, true, true, false),
        Some(DisabledReason::Unsupported)
    );
    assert_eq!(eligibility(false, false, true, true, true), None);
    // Multiple gates can be active; no combination with a failed gate is eligible.
    for mask in 0u8..32 {
        let qa = mask & 1 != 0;
        let offline = mask & 2 != 0;
        let key_valid = mask & 4 != 0;
        let installed = mask & 8 != 0;
        let supported = mask & 16 != 0;
        assert_eq!(
            eligibility(qa, offline, key_valid, installed, supported).is_none(),
            !qa && !offline && key_valid && installed && supported
        );
    }
}

#[test]
fn updater_accepts_only_canonical_stable_semver() {
    assert_eq!(stable_version("0.0.0"), Some(version(0, 0, 0)));
    assert_eq!(stable_version("1.2.3"), Some(version(1, 2, 3)));
    for invalid in [
        "",
        "1",
        "1.2",
        "1.2.3.4",
        "v1.2.3",
        " 1.2.3",
        "1.2.3 ",
        "01.2.3",
        "1.02.3",
        "1.2.03",
        "1.2.-3",
        "1.2.3-beta",
        "1.2.3+build",
        "18446744073709551616.0.0",
        "1.2.3\n",
    ] {
        assert!(
            stable_version(invalid).is_none(),
            "unexpected stable version: {invalid:?}"
        );
    }
}

#[test]
fn updater_candidate_requires_strict_upgrade_and_fixed_installer_path() {
    let current = version(1, 2, 3);
    let newer = version(1, 3, 0);
    let url = asset_url(&newer);
    let candidate = manifest_candidate(
        &bytes(&manifest("1.3.0", url.as_str(), "synthetic-signature")),
        &current,
    )
    .expect("valid manifest policy")
    .expect("strict upgrade available");
    assert_eq!(candidate.version, newer);
    assert_eq!(candidate.url, url);
    assert_eq!(candidate.signature, "synthetic-signature");

    for older in [version(1, 2, 2), current.clone(), version(0, 9, 99)] {
        let old_url = asset_url(&older);
        assert!(
            manifest_candidate(
                &bytes(&manifest(
                    &older.to_string(),
                    old_url.as_str(),
                    "synthetic-signature"
                )),
                &current,
            )
            .expect("valid, non-upgrade manifest")
            .is_none(),
            "equal or older release must not be installed"
        );
    }
    for invalid in ["v1.3.0", "1.3.0-beta.1", "1.3.0+build", "1.3"] {
        assert!(manifest_candidate(
            &bytes(&manifest(invalid, url.as_str(), "synthetic-signature")),
            &current
        )
        .is_err());
    }
}

#[test]
fn updater_manifest_rejects_malformed_oversized_or_unsigned_candidates() {
    let current = version(1, 2, 3);
    let url = asset_url(&version(1, 3, 0));
    for raw in [
        b"not JSON".as_slice(),
        b"{".as_slice(),
        b"\xff\xfe".as_slice(),
        b"null".as_slice(),
    ] {
        assert!(manifest_candidate(raw, &current).is_err());
    }
    let invalid = json!({"version":"1.3.0","platforms":{"windows-i686":{"url":url.as_str(),"signature":"synthetic-signature"}}});
    assert!(manifest_candidate(&bytes(&invalid), &current).is_err());
    let mut missing = manifest("1.3.0", url.as_str(), "synthetic-signature");
    missing["platforms"][TARGET]
        .as_object_mut()
        .unwrap()
        .remove("signature");
    assert!(manifest_candidate(&bytes(&missing), &current).is_err());
    for signature in ["", "\u{00e9}", "synthetic\ninvalid"] {
        assert!(manifest_candidate(
            &bytes(&manifest("1.3.0", url.as_str(), signature)),
            &current
        )
        .is_err());
    }
    let too_long = "s".repeat(8193);
    assert!(manifest_candidate(
        &bytes(&manifest("1.3.0", url.as_str(), &too_long)),
        &current
    )
    .is_err());
    let mut too_big = manifest("1.3.0", url.as_str(), "synthetic-signature");
    too_big["notes"] = Value::String("x".repeat(MAX_MANIFEST_BYTES + 1));
    assert!(manifest_candidate(&bytes(&too_big), &current).is_err());
    assert!(manifest_candidate(&vec![b' '; MAX_MANIFEST_BYTES + 1], &current).is_err());
}

#[test]
fn updater_manifest_rejects_url_and_version_mismatches() {
    let current = version(1, 2, 3);
    let next = version(1, 3, 0);
    let correct = asset_url(&next);
    let mut disallowed = vec![
        asset_url(&version(1, 2, 3)).to_string(),
        "https://github.com/other/repository/releases/download/v1.3.0/Afterglow_1.3.0_x64-setup.exe".into(),
        "https://release-assets.githubusercontent.com/github-production-release-asset/synthetic".into(),
        correct.as_str().replacen("https://", "http://", 1),
        correct.as_str().replacen("github.com", "github.com.attacker.invalid", 1),
        correct.as_str().replacen("github.com", "user@github.com", 1),
        correct.as_str().replacen("github.com", "github.com:444", 1),
        format!("{correct}?ignored=1"),
        format!("{correct}#fragment"),
        correct.as_str().replace("x64-setup.exe", "x86-setup.exe"),
        correct.as_str().replace("x64-setup.exe", "x64-setup.exe.zip"),
        correct.as_str().replace("/v1.3.0/", "/v1.3.1/"),
    ];
    let mut changed = correct.clone();
    changed.set_path("/releases/latest/download/Afterglow_1.3.0_x64-setup.exe");
    disallowed.push(changed.to_string());
    disallowed.push(correct.as_str().replacen("github.com", "github.com:443", 1));
    for raw in disallowed {
        assert!(
            manifest_candidate(
                &bytes(&manifest("1.3.0", &raw, "synthetic-signature")),
                &current
            )
            .is_err(),
            "unapproved installer URL accepted: {raw}"
        );
    }
}

#[test]
fn updater_redirects_require_an_exact_initial_endpoint_and_https_allowlist() {
    let latest = manifest_url();
    let release = version(1, 3, 0);
    let artifact = asset_url(&release);
    assert_eq!(latest.scheme(), "https");
    assert_eq!(latest.host_str(), Some("github.com"));
    assert_eq!(artifact.scheme(), "https");
    assert_eq!(artifact.host_str(), Some("github.com"));
    assert!(latest
        .path()
        .ends_with("/releases/latest/download/latest.json"));
    let tagged_manifest = Url::parse(
        &artifact
            .as_str()
            .replace("Afterglow_1.3.0_x64-setup.exe", "latest.json"),
    )
    .unwrap();
    let cdn = Url::parse("https://release-assets.githubusercontent.com/github-production-release-asset/synthetic?token=fixture").unwrap();
    assert!(redirect_allowed(
        RequestKind::Manifest,
        &[latest.clone()],
        &tagged_manifest
    ));
    assert!(redirect_allowed(
        RequestKind::Manifest,
        &[latest.clone(), tagged_manifest.clone()],
        &cdn
    ));
    assert!(redirect_allowed(
        RequestKind::Artifact,
        &[artifact.clone()],
        &cdn
    ));

    let unapproved = Url::parse("https://unapproved.invalid/release").unwrap();
    assert!(!redirect_allowed(RequestKind::Manifest, &[], &cdn));
    assert!(!redirect_allowed(RequestKind::Artifact, &[], &cdn));
    assert!(!redirect_allowed(
        RequestKind::Manifest,
        &[unapproved.clone()],
        &cdn
    ));
    assert!(!redirect_allowed(
        RequestKind::Artifact,
        &[unapproved.clone()],
        &cdn
    ));
    assert!(!redirect_allowed(
        RequestKind::Artifact,
        &[artifact.clone()],
        &tagged_manifest
    ));
    assert!(!redirect_allowed(
        RequestKind::Manifest,
        &[latest.clone()],
        &artifact
    ));
    assert!(!redirect_allowed(
        RequestKind::Manifest,
        &[
            latest.clone(),
            tagged_manifest.clone(),
            cdn.clone(),
            cdn.clone(),
            cdn.clone()
        ],
        &cdn
    ));
    for url in [
        "http://release-assets.githubusercontent.com/github-production-release-asset/synthetic",
        "https://release-assets.githubusercontent.com.attacker.invalid/github-production-release-asset/synthetic",
        "https://user@release-assets.githubusercontent.com/github-production-release-asset/synthetic",
        "https://release-assets.githubusercontent.com:444/github-production-release-asset/synthetic",
        "https://release-assets.githubusercontent.com/github-production-release-asset/synthetic#fragment",
        "https://release-assets.githubusercontent.com/github-production-release-asset/synthetic",
        "https://release-assets.githubusercontent.com/unrelated?token=fixture",
        "https://release-assets.githubusercontent.com/github-production-release-asset/synthetic?",
        "https://github.com/other/repository/releases/download/v1.3.0/latest.json",
        "https://example.invalid/installer.exe",
    ] {
        let next = Url::parse(url).unwrap();
        assert!(!redirect_allowed(RequestKind::Manifest, &[latest.clone()], &next));
        assert!(!redirect_allowed(RequestKind::Artifact, &[artifact.clone()], &next));
    }
    let excessive_query = Url::parse(&format!(
        "https://release-assets.githubusercontent.com/github-production-release-asset/synthetic?q={}",
        "x".repeat(8193)
    )).unwrap();
    assert!(!redirect_allowed(
        RequestKind::Artifact,
        &[artifact],
        &excessive_query
    ));
}

// Throwaway PUBLIC data produced by official Tauri CLI 2.13.1:
// signer generate --ci; signer sign --app-version 1.2.3.
// Both disposable private keys were removed. Payload is plain synthetic text,
// never an executable, and no production updater trust material is present.
const FIXTURE_PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDMzOEVGNUFENTQxRkM3RUUKUldUdXh4OVVyZldPTTNzdUcrcFlFSEdtS1ZMVTVRU09ROW1TbWJlSkorcFFuTnZIY01qYThkMFAK";
const WRONG_PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDFBQ0Y4REQ3RUVDOUQ0MDcKUldRSDFNbnUxNDNQR3NyUXBnUExRN1FNK1RaK0owWXdtVUlqaE44VlpSRUlaNktqSllNSjdKNTkK";
const FIXTURE_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUdXh4OVVyZldPTTNUajA0a2dBVkRBVXYwemtLdVJSNit1ekpqcEsrelVxWllRVWNwN1d1Ry9VaklwQ2lDS3kwZC9GUW12enluNWtCalNhTlpud01saDB6SVBGWUxMNUE4PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4ODA2NjU2CWZpbGU6Zml4dHVyZS5iaW4JdmVyc2lvbjoxLjIuMwpoRy9weG40Q0s0Y2RFMTZWc1hFVFExQ0ZNZ21rNk9icHFaWk15LzBFN1pUU3hmZFRIeGNEaDdtcmtsYUhFdkh2SW1BVENrVGtKUmQ1aXF5YmV3MHdBQT09Cg==";
const FIXTURE_BYTES: &[u8] = b"Afterglow synthetic updater test payload, not an executable.\n";

fn offline_plugin_updater(public_key: &str) -> tauri_plugin_updater::Updater {
    use tauri_plugin_updater::UpdaterExt;
    // MockRuntime has no native WebView/window. A panic-configured client
    // ensures this verification test cannot accidentally make a request.
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context.config_mut().plugins.0.insert(
        "updater".into(),
        json!({
            "pubkey": public_key,
            "endpoints": [manifest_url().as_str()],
            "requireSignedVersion": true,
            "allowDowngrades": false
        }),
    );
    let app = tauri::test::mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .expect("isolated mock runtime with official updater plugin");
    app.updater_builder()
        .target(TARGET)
        .executable_path("synthetic/Afterglow.exe")
        .configure_client(|_| {
            panic!("offline updater verification must not create a network client")
        })
        .no_proxy()
        .endpoints(vec![manifest_url()])
        .expect("fixed HTTPS endpoint")
        .build()
        .expect("offline updater")
}

fn signed_manifest(announced: &Version, signature: &str) -> Value {
    manifest(
        &announced.to_string(),
        asset_url(announced).as_str(),
        signature,
    )
}

#[test]
fn official_updater_verifies_authentic_fixture_and_rejects_wrong_key_tampered_or_unsigned_bytes() {
    let updater = offline_plugin_updater(FIXTURE_PUBLIC_KEY);
    let metadata = signed_manifest(&version(1, 2, 3), FIXTURE_SIGNATURE);
    let update = updater.restore_update(metadata.clone()).unwrap().unwrap();
    update
        .verify(FIXTURE_BYTES)
        .expect("official updater validates authentic version-bound fixture");
    let mut tampered = FIXTURE_BYTES.to_vec();
    tampered[0] ^= 1;
    assert!(update.verify(&tampered).is_err());

    let wrong_key = offline_plugin_updater(WRONG_PUBLIC_KEY);
    let wrong_update = wrong_key.restore_update(metadata).unwrap().unwrap();
    assert!(wrong_update.verify(FIXTURE_BYTES).is_err());

    let unsigned = signed_manifest(&version(1, 2, 3), "not-a-valid-signature");
    let unsigned_update = updater.restore_update(unsigned).unwrap().unwrap();
    assert!(unsigned_update.verify(FIXTURE_BYTES).is_err());
}

#[test]
fn official_updater_rejects_newer_announced_version_with_valid_old_signature_or_forged_comment() {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let updater = offline_plugin_updater(FIXTURE_PUBLIC_KEY);

    // Artifact bytes remain authentic; only the announced release is newer.
    // The official updater must reject the version mismatch after signature verification.
    let mismatch = updater
        .restore_update(signed_manifest(&version(1, 2, 4), FIXTURE_SIGNATURE))
        .unwrap()
        .unwrap();
    assert!(matches!(
        mismatch.verify(FIXTURE_BYTES),
        Err(tauri_plugin_updater::Error::SignedVersionMismatch { signed, announced })
            if signed == "1.2.3" && announced == "1.2.4"
    ));

    // Forging the trusted comment to agree with that version must fail the
    // cryptographic global-signature check itself.
    let signature_text =
        String::from_utf8(STANDARD.decode(FIXTURE_SIGNATURE.trim()).unwrap()).unwrap();
    assert!(signature_text.contains("version:1.2.3"));
    let forged = STANDARD.encode(signature_text.replace("version:1.2.3", "version:1.2.4"));
    let forged_update = updater
        .restore_update(signed_manifest(&version(1, 2, 4), &forged))
        .unwrap()
        .unwrap();
    assert!(forged_update.verify(FIXTURE_BYTES).is_err());
}

// A third disposable official signer fixture intentionally omits --app-version.
// The valid legacy signature must not be accepted by restore_update.
const UNVERSIONED_PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDAwMTk3NTdCODY2MDVBQ0UKUldUT1dtQ0dlM1VaQUlwa2V0Z1BhRmg4TE93NS9UN2ovMlp4WENqUjlpYVlRU2RTUnAwcUZWWDYK";
const UNVERSIONED_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUT1dtQ0dlM1VaQUhZRE9tWjFlZlFUYkI4SVFlQTRFVXc3VHVPdy9tTEQrdUJyQ2EvQkVqN2RoclptRkdENWNqb3VKUFlzVFZ6MGpncFdaeHgzSUtoc0ZFa25CT2JYOFFnPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4ODA2OTUwCWZpbGU6Zml4dHVyZS5iaW4KME1BMGViMmZmNjFML2duVVFEODAwbW13ZloyRVFLMFJpZ2hJUFZkK0ZFMEZkdGxKaXVLbVZYbC9ncDZDVWsxVjZSeWJ3VHpRU0pxN0xqSTZpamJNQ1E9PQo=";

#[test]
fn official_updater_rejects_cryptographically_valid_legacy_signature_without_signed_version() {
    let updater = offline_plugin_updater(UNVERSIONED_PUBLIC_KEY);
    let update = updater
        .restore_update(signed_manifest(&version(1, 2, 3), UNVERSIONED_SIGNATURE))
        .unwrap()
        .unwrap();
    assert!(matches!(
        update.verify(FIXTURE_BYTES),
        Err(tauri_plugin_updater::Error::MissingSignedVersion)
    ));
}
