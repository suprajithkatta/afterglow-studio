use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::matcher::{normalize_isrc, TrackIdentity};
use crate::models::{LyricDocument, LyricTiming};

/// Difference between Unix epoch (1970-01-01T00:00:00Z) and Apple Reference Date (2001-01-01T00:00:00Z).
/// Swift `JSONEncoder` encodes `Date` by default as `f64` seconds since 2001-01-01T00:00:00Z.
pub const APPLE_REFERENCE_DATE_OFFSET_SECS: f64 = 978_307_200.0;

pub const CURRENT_SCHEMA_VERSION: i32 = 3;
pub const MAX_CACHE_ENTRIES: usize = 320;
pub const MAX_ISRC_ENTRIES: usize = 500;
pub const WORD_HIT_TTL_SECS: f64 = 14.0 * 24.0 * 3600.0;
pub const STANDARD_HIT_TTL_SECS: f64 = 7.0 * 24.0 * 3600.0;
pub const MISS_TTL_SECS: f64 = 3600.0;

/// Returns current wall-clock time as Apple Reference Date seconds (matches Swift `Date()`).
pub fn now_apple_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() - APPLE_REFERENCE_DATE_OFFSET_SECS)
        .unwrap_or(0.0)
}

/// Converts Unix epoch seconds to Swift `Date` JSON reference seconds.
pub fn unix_to_apple_secs(unix_secs: f64) -> f64 {
    unix_secs - APPLE_REFERENCE_DATE_OFFSET_SECS
}

/// Mirrors Swift `UniversalLyricsCache.Entry` in `UniversalLyricsEngine.swift`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<LyricDocument>,
    pub instrumental: bool,
    #[serde(rename = "providerID")]
    pub provider_id: String,
    pub confidence: f64,
    /// Seconds since Apple Reference Date (2001-01-01T00:00:00Z), matching Swift `Date` JSON encoding.
    pub cached_at: f64,
    #[serde(
        default,
        rename = "resolvedISRC",
        skip_serializing_if = "Option::is_none"
    )]
    pub resolved_isrc: Option<String>,
}

impl CacheEntry {
    pub fn ttl_secs(&self) -> f64 {
        if let Some(doc) = &self.document {
            if doc.timing == LyricTiming::Word {
                WORD_HIT_TTL_SECS
            } else {
                STANDARD_HIT_TTL_SECS
            }
        } else if self.instrumental {
            STANDARD_HIT_TTL_SECS
        } else {
            MISS_TTL_SECS
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiskPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schema_version: Option<i32>,
    #[serde(default)]
    entries: HashMap<String, CacheEntry>,
    #[serde(default)]
    isrc_map: HashMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheStats {
    pub entry_count: usize,
    pub isrc_count: usize,
}

#[derive(Default)]
struct InnerState {
    entries: HashMap<String, CacheEntry>,
    isrc_map: HashMap<String, String>,
    loaded: bool,
}

/// Thread-safe equivalent of Swift `actor UniversalLyricsCache`.
/// Preserves `lyrics_cache_v2.json` schema v3, TTLs, LRU eviction, dual-key format, and atomic writes.
pub struct UniversalLyricsCache {
    file_path: PathBuf,
    legacy_lrclib_path: Option<PathBuf>,
    state: Mutex<InnerState>,
}

impl UniversalLyricsCache {
    pub fn new(file_path: impl Into<PathBuf>) -> Self {
        Self {
            file_path: file_path.into(),
            legacy_lrclib_path: None,
            state: Mutex::new(InnerState::default()),
        }
    }

    pub fn with_legacy_lrclib_path(
        file_path: impl Into<PathBuf>,
        legacy_lrclib_path: impl Into<PathBuf>,
    ) -> Self {
        Self {
            file_path: file_path.into(),
            legacy_lrclib_path: Some(legacy_lrclib_path.into()),
            state: Mutex::new(InnerState::default()),
        }
    }

    /// Mirrors Swift `UniversalLyricsCache.cacheKey(providerID:track:isrc:)`.
    pub fn cache_key(provider_id: &str, track: &TrackIdentity, isrc: Option<&str>) -> String {
        if let Some(normalized) = normalize_isrc(isrc) {
            format!("{provider_id}|isrc:{normalized}")
        } else {
            let rounded_duration = track.duration.round() as i64;
            format!("{provider_id}|{}|{rounded_duration}", track.identity_key())
        }
    }

    /// Mirrors Swift `UniversalLyricsCache.lookup(key:now:)`.
    pub fn lookup(&self, key: &str, now_apple_secs: f64) -> Option<CacheEntry> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.load_if_needed(&mut guard);

        let entry = guard.entries.get(key)?.clone();
        let ttl = entry.ttl_secs();
        if (now_apple_secs - entry.cached_at) > ttl {
            guard.entries.remove(key);
            self.save_locked(&guard);
            return None;
        }
        Some(entry)
    }

    /// Mirrors Swift `UniversalLyricsCache.store(key:entry:)`.
    pub fn store(&self, key: impl Into<String>, entry: CacheEntry) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.load_if_needed(&mut guard);

        guard.entries.insert(key.into(), entry);
        if guard.entries.len() > MAX_CACHE_ENTRIES {
            let excess = guard.entries.len() - MAX_CACHE_ENTRIES;
            let mut by_age: Vec<(String, f64)> = guard
                .entries
                .iter()
                .map(|(k, v)| (k.clone(), v.cached_at))
                .collect();
            by_age.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
            for (old_key, _) in by_age.into_iter().take(excess) {
                guard.entries.remove(&old_key);
            }
        }
        self.save_locked(&guard);
    }

    /// Mirrors Swift `UniversalLyricsCache.lookupISRC(identity:)`.
    pub fn lookup_isrc(&self, identity: &str) -> Option<String> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.load_if_needed(&mut guard);
        guard.isrc_map.get(identity).cloned()
    }

    /// Mirrors Swift `UniversalLyricsCache.storeISRC(identity:isrc:)`.
    pub fn store_isrc(&self, identity: impl Into<String>, isrc: &str) {
        let Some(normalized) = normalize_isrc(Some(isrc)) else {
            return;
        };
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.load_if_needed(&mut guard);

        guard.isrc_map.insert(identity.into(), normalized);
        if guard.isrc_map.len() > MAX_ISRC_ENTRIES {
            let excess = guard.isrc_map.len() - MAX_ISRC_ENTRIES;
            // Deterministic eviction (Swift removes arbitrary Dictionary.keys.prefix(excess)).
            let mut keys: Vec<String> = guard.isrc_map.keys().cloned().collect();
            keys.sort();
            for key in keys.into_iter().take(excess) {
                guard.isrc_map.remove(&key);
            }
        }
        self.save_locked(&guard);
    }

    pub fn stats(&self) -> CacheStats {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.load_if_needed(&mut guard);
        CacheStats {
            entry_count: guard.entries.len(),
            isrc_count: guard.isrc_map.len(),
        }
    }

    /// Mirrors Swift `UniversalLyricsCache.clear()`.
    pub fn clear(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.entries.clear();
        guard.isrc_map.clear();
        guard.loaded = true;
        let _ = fs::remove_file(&self.file_path);
        if let Some(legacy) = &self.legacy_lrclib_path {
            let _ = fs::remove_file(legacy);
        }
    }

    /// Imports entries from legacy `lrclib_cache.json` bytes using a caller-supplied record converter
    /// (provided by Subsystem 6's `LRCLIBRecordConverter` without introducing provider coupling here).
    pub fn migrate_legacy_entries<F>(&self, converter: F) -> usize
    where
        F: Fn(&str, &serde_json::Value) -> Option<(Option<LyricDocument>, bool, f64)>,
    {
        let Some(legacy_path) = &self.legacy_lrclib_path else {
            return 0;
        };
        let Ok(raw) = fs::read_to_string(legacy_path) else {
            return 0;
        };
        let Ok(legacy_map) = serde_json::from_str::<HashMap<String, serde_json::Value>>(&raw)
        else {
            return 0;
        };

        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.load_if_needed(&mut guard);
        let mut imported = 0;
        for (key, value) in legacy_map {
            if let Some((doc, instrumental, cached_at)) = converter(&key, &value) {
                let confidence = if doc.is_some() { 0.85 } else { 0.0 };
                let cache_key = format!("lrclib|{key}");
                guard.entries.insert(
                    cache_key,
                    CacheEntry {
                        document: doc,
                        instrumental,
                        provider_id: "lrclib".to_string(),
                        confidence,
                        cached_at,
                        resolved_isrc: None,
                    },
                );
                imported += 1;
            }
        }
        if imported > 0 {
            self.save_locked(&guard);
        }
        imported
    }

    fn load_if_needed(&self, guard: &mut InnerState) {
        if guard.loaded {
            return;
        }
        guard.loaded = true;

        let Ok(data) = fs::read(&self.file_path) else {
            return;
        };
        let Ok(decoded) = serde_json::from_slice::<DiskPayload>(&data) else {
            return;
        };
        let schema = decoded.schema_version.unwrap_or(2);
        guard.isrc_map = decoded.isrc_map;
        if schema < CURRENT_SCHEMA_VERSION {
            // Schema v2 -> v3 migration: drop negative misses, keep hits & instrumental entries.
            guard.entries = decoded
                .entries
                .into_iter()
                .filter(|(_, entry)| entry.document.is_some() || entry.instrumental)
                .collect();
            self.save_locked(guard);
        } else {
            guard.entries = decoded.entries;
        }
    }

    fn save_locked(&self, guard: &InnerState) {
        if let Some(parent) = self.file_path.parent() {
            if fs::create_dir_all(parent).is_err() {
                return;
            }
        }
        let payload = DiskPayload {
            schema_version: Some(CURRENT_SCHEMA_VERSION),
            entries: guard.entries.clone(),
            isrc_map: guard.isrc_map.clone(),
        };
        let Ok(data) = serde_json::to_vec(&payload) else {
            return;
        };
        let _ = write_atomic(&self.file_path, &data);
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let tmp_name = format!(
        ".{}.tmp.{}",
        path.file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_else(|| "cache".into()),
        std::process::id()
    );
    let tmp_path = parent.join(tmp_name);
    fs::write(&tmp_path, bytes)?;
    match fs::rename(&tmp_path, path) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            Err(err)
        }
    }
}
