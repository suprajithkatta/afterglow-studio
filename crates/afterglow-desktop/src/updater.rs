//! Windows-only, opt-in updater coordinator. The WebView never controls a
//! network endpoint, key, version, path, headers or installer arguments.
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use reqwest::{redirect::Policy, Client, Url};
use semver::Version;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::watch;

use crate::state::AppState;

const EVENT: &str = "afterglow://update-status";
const RELEASE_PREFIX: &str = "https://github.com/suprajithkatta/afterglow-studio/releases/";
const TARGET: &str = "windows-x86_64-nsis";
const CDN_HOST: &str = "release-assets.githubusercontent.com";
pub(crate) const MAX_MANIFEST_BYTES: usize = 128 * 1024;
pub(crate) const MAX_INSTALLER_BYTES: usize = 128 * 1024 * 1024;
const MAX_REDIRECTS: usize = 4;
const PERIODIC_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum UpdateError {
    Network,
    Manifest,
    Version,
    Signature,
    Size,
    Installation,
    Busy,
    Preference,
    Confirmation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum DisabledReason {
    Qa,
    Offline,
    Unconfigured,
    Portable,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Phase {
    Disabled,
    Idle,
    Checking,
    Current,
    Available,
    Downloading,
    Ready,
    Installing,
    Error,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateStatus {
    phase: Phase,
    current_version: String,
    version: Option<String>,
    received_bytes: u64,
    total_bytes: Option<u64>,
    periodic_checks: bool,
    error_category: Option<UpdateError>,
    disabled_reason: Option<DisabledReason>,
    revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RequestKind {
    Manifest,
    Artifact,
}

#[derive(Debug)]
pub(crate) struct CandidateManifest {
    pub(crate) version: Version,
    pub(crate) url: Url,
    pub(crate) signature: String,
}

pub(crate) fn stable_version(raw: &str) -> Option<Version> {
    if raw.len() > 64 {
        return None;
    }
    let version = Version::parse(raw).ok()?;
    if !version.pre.is_empty() || !version.build.is_empty() || version.to_string() != raw {
        return None;
    }
    Some(version)
}

pub(crate) fn manifest_url() -> Url {
    Url::parse(&format!("{RELEASE_PREFIX}latest/download/latest.json"))
        .expect("fixed update manifest URL")
}

pub(crate) fn asset_url(version: &Version) -> Url {
    Url::parse(&format!(
        "{RELEASE_PREFIX}download/v{version}/Afterglow_{version}_x64-setup.exe"
    ))
    .expect("fixed versioned updater URL")
}

fn valid_https(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none()
}

fn release_tag_manifest(url: &Url) -> bool {
    if !valid_https(url) || url.host_str() != Some("github.com") || url.query().is_some() {
        return false;
    }
    let Some(suffix) = url
        .as_str()
        .strip_prefix(&format!("{RELEASE_PREFIX}download/v"))
    else {
        return false;
    };
    let Some(tag) = suffix.strip_suffix("/latest.json") else {
        return false;
    };
    stable_version(tag).is_some()
}

fn valid_artifact_origin(url: &Url) -> bool {
    if !valid_https(url) || url.host_str() != Some("github.com") || url.query().is_some() {
        return false;
    }
    let Some(suffix) = url
        .as_str()
        .strip_prefix(&format!("{RELEASE_PREFIX}download/v"))
    else {
        return false;
    };
    let Some((tag, _)) = suffix.split_once('/') else {
        return false;
    };
    stable_version(tag).is_some_and(|version| *url == asset_url(&version))
}

fn valid_release_cdn(url: &Url) -> bool {
    valid_https(url)
        && url.host_str() == Some(CDN_HOST)
        && url.path().starts_with("/github-production-release-asset/")
        && url
            .query()
            .is_some_and(|query| !query.is_empty() && query.len() <= 8192)
}

/// Trust only the fixed GitHub release origin and its signed asset CDN.
pub(crate) fn redirect_allowed(kind: RequestKind, previous: &[Url], next: &Url) -> bool {
    if previous.is_empty() || previous.len() > MAX_REDIRECTS || !valid_https(next) {
        return false;
    }
    let first = &previous[0];
    let last = previous.last().unwrap();
    match kind {
        RequestKind::Manifest => {
            if *first != manifest_url()
                || previous
                    .iter()
                    .skip(1)
                    .any(|url| !release_tag_manifest(url) && !valid_release_cdn(url))
            {
                return false;
            }
            valid_release_cdn(next)
                || (last.host_str() == Some("github.com") && release_tag_manifest(next))
        }
        RequestKind::Artifact => {
            valid_artifact_origin(first)
                && previous.iter().skip(1).all(valid_release_cdn)
                && valid_release_cdn(next)
        }
    }
}

pub(crate) fn manifest_candidate(
    bytes: &[u8],
    current: &Version,
) -> Result<Option<CandidateManifest>, UpdateError> {
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(UpdateError::Size);
    }
    let raw: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| UpdateError::Manifest)?;
    let version = raw
        .get("version")
        .and_then(|value| value.as_str())
        .and_then(stable_version)
        .ok_or(UpdateError::Version)?;
    if version <= *current {
        return Ok(None);
    }
    let target = raw
        .get("platforms")
        .and_then(|platforms| platforms.get(TARGET))
        .ok_or(UpdateError::Manifest)?;
    let expected = asset_url(&version);
    let url = target
        .get("url")
        .and_then(|value| value.as_str())
        .filter(|url| *url == expected.as_str())
        .ok_or(UpdateError::Manifest)?;
    let signature = target
        .get("signature")
        .and_then(|value| value.as_str())
        .filter(|signature| {
            !signature.is_empty()
                && signature.len() <= 8192
                && signature.bytes().all(|byte| byte.is_ascii_graphic())
        })
        .ok_or(UpdateError::Signature)?;
    Ok(Some(CandidateManifest {
        version,
        url: Url::parse(url).map_err(|_| UpdateError::Manifest)?,
        signature: signature.to_owned(),
    }))
}

pub(crate) fn eligibility(
    qa: bool,
    offline: bool,
    key_valid: bool,
    installed: bool,
    supported: bool,
) -> Option<DisabledReason> {
    if qa {
        Some(DisabledReason::Qa)
    } else if !supported {
        Some(DisabledReason::Unsupported)
    } else if offline {
        Some(DisabledReason::Offline)
    } else if !key_valid {
        Some(DisabledReason::Unconfigured)
    } else if !installed {
        Some(DisabledReason::Portable)
    } else {
        None
    }
}

// The production key is supplied only by the authorized release build.
// Runtime environment variables and settings cannot override it.
fn public_key() -> Option<&'static str> {
    static KEY: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
    *KEY.get_or_init(|| {
        let value = option_env!("AFTERGLOW_UPDATE_PUBLIC_KEY")?.trim();
        if value.is_empty() || value.len() > 4096 {
            return None;
        }
        let decoded = STANDARD.decode(value).ok()?;
        let decoded = std::str::from_utf8(&decoded).ok()?;
        minisign_verify::PublicKey::decode(decoded).ok()?;
        Some(value)
    })
}

fn supported_build() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
        // The installer restarts the current process. Reject command-line
        // overrides instead of forwarding any arbitrary launch arguments.
        && std::env::args_os().count() == 1
}

fn disabled_reason(app: &AppHandle) -> Option<DisabledReason> {
    let Some(state) = app.try_state::<AppState>() else {
        return Some(DisabledReason::Unsupported);
    };
    let qa = state.is_offline_window_qa();
    let offline = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .offline_only_mode;
    let supported = supported_build();
    // Never inspect installation registry/files in an offline/QA,
    // unsupported or unconfigured build.
    let key_valid = !qa && supported && !offline && public_key().is_some();
    let installed = key_valid && installed_per_user_nsis();
    eligibility(qa, offline, key_valid, installed, supported)
}

#[cfg(windows)]
fn registry_string(value: &str) -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let wide = |s: &str| {
        s.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    };
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Afterglow");
    let value = wide(value);
    let mut count = 0u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut count,
        )
    };
    if result != ERROR_SUCCESS || count < 2 || count > 8192 || count % 2 != 0 {
        return None;
    }
    let mut data = vec![0u16; (count / 2) as usize];
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            data.as_mut_ptr().cast(),
            &mut count,
        )
    };
    if result != ERROR_SUCCESS || count < 2 || count as usize > data.len() * 2 || count % 2 != 0 {
        return None;
    }
    data.truncate((count / 2) as usize);
    if data.pop() != Some(0) || data.contains(&0) {
        return None;
    }
    String::from_utf16(&data).ok()
}

#[cfg(windows)]
fn installed_per_user_nsis() -> bool {
    // The portable file is copied from the NSIS-bundled executable, so a
    // bundle-type marker is insufficient. Require the actual current EXE and
    // its uninstaller to match the per-user registry's exact install location,
    // main binary name and current version. Never probe an arbitrary registry
    // path: check it lexically against our running executable first.
    fn check() -> Option<()> {
        use std::path::{Component, Prefix};
        let exe = std::env::current_exe().ok()?;
        let parent = exe.parent()?;
        let mut components = parent.components();
        match components.next()? {
            Component::Prefix(prefix) => {
                if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) {
                    return None;
                }
            }
            _ => return None,
        }
        if parent
            .components()
            .any(|part| matches!(part, Component::ParentDir))
        {
            return None;
        }
        let location = registry_string("InstallLocation")?;
        let location = Path::new(location.trim_matches('"'));
        let binary = registry_string("MainBinaryName")?;
        let uninstall = registry_string("UninstallString")?;
        let uninstaller = parent.join("uninstall.exe");
        let version = registry_string("DisplayVersion")?;
        let equal = |a: &Path, b: &Path| {
            a.to_str()
                .zip(b.to_str())
                .is_some_and(|(x, y)| x.eq_ignore_ascii_case(y))
        };
        if version != env!("CARGO_PKG_VERSION")
            || !equal(location, parent)
            || !exe.file_name()?.to_str()?.eq_ignore_ascii_case(&binary)
            || !equal(Path::new(uninstall.trim_matches('"')), &uninstaller)
        {
            return None;
        }
        let actual = std::fs::canonicalize(&exe).ok()?;
        let installed = std::fs::canonicalize(location.join(&binary)).ok()?;
        let expected_uninstaller = std::fs::canonicalize(&uninstaller).ok()?;
        if !equal(&actual, &installed)
            || !actual.is_file()
            || !expected_uninstaller.is_file()
            || expected_uninstaller.parent() != actual.parent()
        {
            return None;
        }
        Some(())
    }
    check().is_some()
}

#[cfg(not(windows))]
fn installed_per_user_nsis() -> bool {
    false
}

fn client(kind: RequestKind) -> Result<Client, UpdateError> {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    Client::builder()
        .no_proxy()
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(match kind {
            RequestKind::Manifest => Duration::from_secs(25),
            RequestKind::Artifact => Duration::from_secs(300),
        })
        .redirect(Policy::custom(move |attempt| {
            if redirect_allowed(kind, attempt.previous(), attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("Blocked updater redirect")
            }
        }))
        .user_agent("Afterglow-Updater")
        .build()
        .map_err(|_| UpdateError::Network)
}

async fn fetch_bounded(
    url: Url,
    kind: RequestKind,
    maximum: usize,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, UpdateError> {
    let mut response = client(kind)?
        .get(url)
        .header(
            reqwest::header::ACCEPT,
            match kind {
                RequestKind::Manifest => "application/json",
                RequestKind::Artifact => "application/octet-stream",
            },
        )
        .send()
        .await
        .map_err(|_| UpdateError::Network)?;
    if !response.status().is_success() {
        return Err(UpdateError::Network);
    }
    let total = response.content_length();
    if total.is_some_and(|total| total > maximum as u64) {
        return Err(UpdateError::Size);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| UpdateError::Network)? {
        if chunk.len() > maximum.saturating_sub(bytes.len()) {
            return Err(UpdateError::Size);
        }
        bytes.extend_from_slice(&chunk);
        progress(bytes.len() as u64, total);
    }
    if bytes.is_empty() || total.is_some_and(|total| total != bytes.len() as u64) {
        return Err(UpdateError::Network);
    }
    Ok(bytes)
}

fn pe_executable(bytes: &[u8]) -> bool {
    if bytes.len() < 64 || !bytes.starts_with(b"MZ") {
        return false;
    }
    let offset = u32::from_le_bytes(bytes[60..64].try_into().unwrap()) as usize;
    bytes
        .get(offset..offset.saturating_add(4))
        .is_some_and(|magic| magic == b"PE\0\0")
}

#[derive(Clone)]
struct Pending {
    update: Update,
    prepared: Arc<AtomicBool>,
}

struct Ready {
    pending: Pending,
    bytes: Vec<u8>,
}

fn restore_candidate(
    app: &AppHandle,
    candidate: CandidateManifest,
) -> Result<Pending, UpdateError> {
    let key = public_key().ok_or(UpdateError::Signature)?;
    let prepared = Arc::new(AtomicBool::new(false));
    let prepared_exit = Arc::clone(&prepared);
    let exit_app = app.clone();
    let updater = app
        .updater_builder()
        .pubkey(key)
        .target(TARGET)
        .endpoints(vec![manifest_url()])
        .map_err(|_| UpdateError::Manifest)?
        .no_proxy()
        .clear_installer_args()
        .version_comparator(|current, release| {
            release.version > current
                && release.version.pre.is_empty()
                && release.version.build.is_empty()
        })
        .on_before_exit(move || {
            prepared_exit.store(true, Ordering::Release);
            if let Some(state) = exit_app.try_state::<AppState>() {
                state.shutdown_for_exit(&exit_app);
            }
        })
        .build()
        .map_err(|_| UpdateError::Manifest)?;
    // Never retain arbitrary release notes, platform URLs or other manifest
    // fields. restore_update forces signed-version verification even when
    // restoring untrusted metadata without making any plugin HTTP request.
    let data = serde_json::json!({
        "version": candidate.version.to_string(),
        "platforms": { (TARGET): {
            "url": candidate.url.as_str(), "signature": candidate.signature
        } }
    });
    let update = updater
        .restore_update(data)
        .map_err(|_| UpdateError::Manifest)?
        .ok_or(UpdateError::Version)?;
    if update.version != candidate.version.to_string()
        || update.download_url != candidate.url
        || update.target != TARGET
    {
        return Err(UpdateError::Version);
    }
    Ok(Pending { update, prepared })
}

fn read_periodic_preference(path: &Path) -> bool {
    use std::io::Read;
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut bytes = Vec::new();
    file.take(9).read_to_end(&mut bytes).is_ok() && bytes == b"true"
}

struct Inner {
    status: UpdateStatus,
    epoch: u64,
    pending: Option<Pending>,
    ready: Option<Ready>,
    last_check: Option<Instant>,
    periodic_check_in_flight: bool,
    last_progress: Instant,
}

pub(crate) struct UpdateCoordinator {
    inner: Mutex<Inner>,
    cancel: watch::Sender<u64>,
    preference_path: PathBuf,
    install_policy: Mutex<()>,
    stopped: AtomicBool,
    periodic_started: AtomicBool,
}

impl UpdateCoordinator {
    pub(crate) fn new(data_dir: &Path, qa: bool) -> Arc<Self> {
        let preference_path = data_dir.join("periodic-update-checks");
        let periodic_checks = !qa && read_periodic_preference(&preference_path);
        let (cancel, _) = watch::channel(0u64);
        Arc::new(Self {
            inner: Mutex::new(Inner {
                status: UpdateStatus {
                    phase: Phase::Idle,
                    current_version: env!("CARGO_PKG_VERSION").into(),
                    version: None,
                    received_bytes: 0,
                    total_bytes: None,
                    periodic_checks,
                    error_category: None,
                    disabled_reason: None,
                    revision: 0,
                },
                epoch: 0,
                pending: None,
                ready: None,
                last_check: None,
                periodic_check_in_flight: false,
                last_progress: Instant::now(),
            }),
            cancel,
            preference_path,
            install_policy: Mutex::new(()),
            stopped: AtomicBool::new(false),
            periodic_started: AtomicBool::new(false),
        })
    }

    // Settings may change offline-only policy while downloads are active.
    // Serialize the final authorized installer launch with saving that policy.
    // Shutdown never acquires this lock.
    pub(crate) fn lock_install_policy(&self) -> std::sync::MutexGuard<'_, ()> {
        self.install_policy
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn publish_locked(inner: &mut Inner) -> UpdateStatus {
        inner.status.revision = inner.status.revision.saturating_add(1);
        inner.status.clone()
    }

    fn emit(app: &AppHandle, status: &UpdateStatus) {
        let _ = app.emit(EVENT, status);
    }

    fn invalidate(&self, inner: &mut Inner) {
        inner.epoch = inner.epoch.wrapping_add(1);
        self.cancel.send_replace(inner.epoch);
        inner.pending = None;
        inner.ready = None;
        inner.periodic_check_in_flight = false;
        inner.status.version = None;
        inner.status.received_bytes = 0;
        inner.status.total_bytes = None;
        inner.status.error_category = None;
    }

    pub(crate) fn status(&self, app: &AppHandle) -> UpdateStatus {
        let reason = disabled_reason(app);
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let changed = if let Some(reason) = reason {
            if inner.status.phase != Phase::Disabled || inner.status.disabled_reason != Some(reason)
            {
                self.invalidate(&mut inner);
                inner.status.phase = Phase::Disabled;
                inner.status.disabled_reason = Some(reason);
                true
            } else {
                false
            }
        } else if inner.status.phase == Phase::Disabled && !self.stopped.load(Ordering::Acquire) {
            inner.status.phase = Phase::Idle;
            inner.status.disabled_reason = None;
            true
        } else {
            false
        };
        let status = if changed {
            Self::publish_locked(&mut inner)
        } else {
            inner.status.clone()
        };
        drop(inner);
        if changed {
            Self::emit(app, &status);
        }
        status
    }

    pub(crate) fn set_periodic(&self, app: &AppHandle, enabled: bool) -> UpdateStatus {
        let status = self.status(app);
        if (enabled && status.phase == Phase::Disabled) || self.stopped.load(Ordering::Acquire) {
            return status;
        }
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.status.periodic_checks == enabled {
            return inner.status.clone();
        }
        // QA overrides cannot edit the real app's preference; its data
        // directory is isolated independently. Opt-out works even offline.
        match afterglow_platform_win::write_file_atomic(
            &self.preference_path,
            if enabled { "true" } else { "false" },
        ) {
            Ok(()) => {
                inner.status.periodic_checks = enabled;
                if !enabled && inner.periodic_check_in_flight {
                    self.invalidate(&mut inner);
                    inner.status.phase = Phase::Idle;
                }
            }
            Err(_) => {
                inner.status.error_category = Some(UpdateError::Preference);
                if !matches!(
                    inner.status.phase,
                    Phase::Disabled | Phase::Checking | Phase::Downloading | Phase::Installing
                ) {
                    inner.status.phase = Phase::Error;
                }
            }
        }
        let status = Self::publish_locked(&mut inner);
        drop(inner);
        Self::emit(app, &status);
        status
    }

    fn finish_error(&self, app: &AppHandle, epoch: u64, error: UpdateError) -> UpdateStatus {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.epoch != epoch {
            return inner.status.clone();
        }
        self.invalidate(&mut inner);
        inner.status.phase = Phase::Error;
        inner.status.error_category = Some(error);
        let status = Self::publish_locked(&mut inner);
        drop(inner);
        Self::emit(app, &status);
        status
    }

    pub(crate) async fn check(&self, app: &AppHandle) -> UpdateStatus {
        self.check_internal(app, false).await
    }

    async fn check_internal(&self, app: &AppHandle, periodic: bool) -> UpdateStatus {
        let status = self.status(app);
        if status.phase == Phase::Disabled || self.stopped.load(Ordering::Acquire) {
            return status;
        }
        let (epoch, mut cancel, status) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if (periodic && !inner.status.periodic_checks)
                || !matches!(
                    inner.status.phase,
                    Phase::Idle | Phase::Current | Phase::Error
                )
            {
                return inner.status.clone();
            }
            self.invalidate(&mut inner);
            inner.status.phase = Phase::Checking;
            inner.periodic_check_in_flight = periodic;
            inner.last_check = Some(Instant::now());
            (
                inner.epoch,
                self.cancel.subscribe(),
                Self::publish_locked(&mut inner),
            )
        };
        Self::emit(app, &status);
        let result = tokio::select! {
            _ = cancel.changed() => return self.status(app),
            result = fetch_bounded(manifest_url(), RequestKind::Manifest, MAX_MANIFEST_BYTES, |_, _| {}) => result,
        };
        let current = match stable_version(env!("CARGO_PKG_VERSION")) {
            Some(current) => current,
            None => return self.finish_error(app, epoch, UpdateError::Version),
        };
        let result = result
            .and_then(|bytes| manifest_candidate(&bytes, &current))
            .and_then(|candidate| {
                candidate
                    .map(|candidate| restore_candidate(app, candidate))
                    .transpose()
            });
        if disabled_reason(app).is_some() {
            return self.status(app);
        }
        let candidate = match result {
            Ok(candidate) => candidate,
            Err(error) => return self.finish_error(app, epoch, error),
        };
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.epoch != epoch {
            return inner.status.clone();
        }
        inner.periodic_check_in_flight = false;
        inner.status.phase = if let Some(candidate) = candidate {
            inner.status.version = Some(candidate.update.version.clone());
            inner.pending = Some(candidate);
            Phase::Available
        } else {
            Phase::Current
        };
        let status = Self::publish_locked(&mut inner);
        drop(inner);
        Self::emit(app, &status);
        status
    }

    fn progress(&self, app: &AppHandle, epoch: u64, received: u64, total: Option<u64>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.epoch != epoch || inner.status.phase != Phase::Downloading {
            return;
        }
        if inner.last_progress.elapsed() < Duration::from_millis(150) {
            return;
        }
        inner.status.received_bytes = received;
        inner.status.total_bytes = total;
        inner.last_progress = Instant::now();
        let status = Self::publish_locked(&mut inner);
        drop(inner);
        Self::emit(app, &status);
    }

    pub(crate) async fn download(&self, app: &AppHandle) -> UpdateStatus {
        let status = self.status(app);
        if status.phase == Phase::Disabled || self.stopped.load(Ordering::Acquire) {
            return status;
        }
        let (epoch, pending, mut cancel, status) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.status.phase != Phase::Available {
                return inner.status.clone();
            }
            let Some(pending) = inner.pending.take() else {
                return inner.status.clone();
            };
            inner.epoch = inner.epoch.wrapping_add(1);
            self.cancel.send_replace(inner.epoch);
            inner.status.phase = Phase::Downloading;
            inner.status.received_bytes = 0;
            inner.status.total_bytes = None;
            inner.last_progress = Instant::now() - Duration::from_secs(1);
            (
                inner.epoch,
                pending,
                self.cancel.subscribe(),
                Self::publish_locked(&mut inner),
            )
        };
        Self::emit(app, &status);
        let result = tokio::select! {
            _ = cancel.changed() => return self.status(app),
            result = fetch_bounded(
                pending.update.download_url.clone(),
                RequestKind::Artifact,
                MAX_INSTALLER_BYTES,
                |received, total| self.progress(app, epoch, received, total),
            ) => result,
        };
        let bytes = match result {
            Ok(bytes) => bytes,
            Err(error) => return self.finish_error(app, epoch, error),
        };
        if disabled_reason(app).is_some() {
            return self.status(app);
        }
        if !pe_executable(&bytes) {
            return self.finish_error(app, epoch, UpdateError::Installation);
        }
        let verified = tokio::task::spawn_blocking(move || {
            pending
                .update
                .verify(&bytes)
                .map(|_| Ready { pending, bytes })
                .map_err(|_| UpdateError::Signature)
        })
        .await;
        let ready = match verified {
            Ok(Ok(ready)) => ready,
            _ => return self.finish_error(app, epoch, UpdateError::Signature),
        };
        if disabled_reason(app).is_some() {
            return self.status(app);
        }
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.epoch != epoch {
            return inner.status.clone();
        }
        inner.status.received_bytes = ready.bytes.len() as u64;
        inner.status.total_bytes = Some(ready.bytes.len() as u64);
        inner.status.phase = Phase::Ready;
        inner.ready = Some(ready);
        let status = Self::publish_locked(&mut inner);
        drop(inner);
        Self::emit(app, &status);
        status
    }

    pub(crate) fn discard(&self, app: &AppHandle) -> UpdateStatus {
        self.status(app);
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(inner.status.phase, Phase::Disabled | Phase::Installing) {
            return inner.status.clone();
        }
        self.invalidate(&mut inner);
        inner.status.phase = Phase::Idle;
        let status = Self::publish_locked(&mut inner);
        drop(inner);
        Self::emit(app, &status);
        status
    }

    pub(crate) async fn install(&self, app: &AppHandle, window: &WebviewWindow) -> UpdateStatus {
        let status = self.status(app);
        if status.phase == Phase::Disabled || self.stopped.load(Ordering::Acquire) {
            return status;
        }
        let (epoch, ready, status) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.status.phase != Phase::Ready {
                return inner.status.clone();
            }
            let Some(ready) = inner.ready.take() else {
                return inner.status.clone();
            };
            inner.epoch = inner.epoch.wrapping_add(1);
            self.cancel.send_replace(inner.epoch);
            inner.status.phase = Phase::Installing;
            (inner.epoch, ready, Self::publish_locked(&mut inner))
        };
        Self::emit(app, &status);
        let target = window.clone();
        let version = ready.pending.update.version.clone();
        let confirmed =
            match tokio::task::spawn_blocking(move || confirm_install(&target, &version)).await {
                Ok(Ok(answer)) => answer,
                _ => return self.finish_error(app, epoch, UpdateError::Confirmation),
            };
        if disabled_reason(app).is_some() {
            return self.status(app);
        }
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.epoch != epoch {
                return inner.status.clone();
            }
            if !confirmed {
                inner.ready = Some(ready);
                inner.status.phase = Phase::Ready;
                let status = Self::publish_locked(&mut inner);
                drop(inner);
                Self::emit(app, &status);
                return status;
            }
        }
        let prepared = Arc::clone(&ready.pending.prepared);
        let install_app = app.clone();
        let outcome = tokio::task::spawn_blocking(move || {
            // Recheck eligibility (including installer registry and offline
            // policy) and strict newer version immediately before installation.
            let state = install_app
                .try_state::<AppState>()
                .ok_or(UpdateError::Installation)?;
            let _policy = state.updater.lock_install_policy();
            if disabled_reason(&install_app).is_some()
                || state.updater.stopped.load(Ordering::Acquire)
            {
                return Err(UpdateError::Installation);
            }
            let current = stable_version(env!("CARGO_PKG_VERSION")).ok_or(UpdateError::Version)?;
            let version =
                stable_version(&ready.pending.update.version).ok_or(UpdateError::Version)?;
            if version <= current || !pe_executable(&ready.bytes) {
                return Err(UpdateError::Version);
            }
            // The pinned plugin re-verifies signature AND signed version,
            // writes only to its own temp installer and executes the NSIS
            // update path. On successful Windows launch this does not return.
            ready
                .pending
                .update
                .install(&ready.bytes)
                .map_err(|_| UpdateError::Installation)
        })
        .await;
        let error = match outcome {
            Ok(Err(error)) => error,
            _ => UpdateError::Installation,
        };
        if prepared.load(Ordering::Acquire) {
            // The plugin's on_before_exit hook runs before ShellExecute. If
            // spawning the verified installer fails after shutdown, don't
            // leave a half-shut-down application running.
            report_install_launch_failure();
            app.exit(1);
        }
        self.finish_error(app, epoch, error)
    }

    pub(crate) fn start_periodic(self: &Arc<Self>, app: AppHandle) {
        if self.periodic_started.swap(true, Ordering::AcqRel) {
            return;
        }
        let coordinator = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                if coordinator.stopped.load(Ordering::Acquire) {
                    break;
                }
                let status = coordinator.status(&app);
                let due = {
                    let inner = coordinator.inner.lock().unwrap_or_else(|e| e.into_inner());
                    status.periodic_checks
                        && matches!(status.phase, Phase::Idle | Phase::Current | Phase::Error)
                        && inner
                            .last_check
                            .is_none_or(|last| last.elapsed() >= PERIODIC_INTERVAL)
                };
                if due {
                    // Periodic checks only announce availability. No auto
                    // download, install, notification or restart.
                    let _ = coordinator.check_internal(&app, true).await;
                }
            }
        });
    }

    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        self.invalidate(&mut inner);
    }
}

#[cfg(windows)]
fn confirm_install(window: &WebviewWindow, version: &str) -> Result<bool, UpdateError> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_YESNO,
    };
    if stable_version(version).is_none() {
        return Err(UpdateError::Version);
    }
    let owner = window.hwnd().map_err(|_| UpdateError::Confirmation)?.0;
    if owner.is_null() {
        return Err(UpdateError::Confirmation);
    }
    let wide = |s: &str| {
        s.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    };
    let title = wide("Afterglow update");
    let body = wide(&format!(
        "Install verified Afterglow {version} and restart Afterglow? Your settings will be kept."
    ));
    let answer = unsafe {
        MessageBoxW(
            owner,
            body.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        )
    };
    if answer == 0 {
        return Err(UpdateError::Confirmation);
    }
    Ok(answer == IDYES)
}

#[cfg(not(windows))]
fn confirm_install(_: &WebviewWindow, _: &str) -> Result<bool, UpdateError> {
    Err(UpdateError::Confirmation)
}

#[cfg(windows)]
fn report_install_launch_failure() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let wide = |s: &str| {
        s.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    };
    let title = wide("Afterglow update");
    let body =
        wide("The verified installer could not be started. Please reopen Afterglow and try again.");
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn report_install_launch_failure() {}
