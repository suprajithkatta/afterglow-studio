//! Backend-owned, opt-in shader verification file I/O. Never enabled by a WebView URL.
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_PNG_BYTES: usize = 24 * 1024 * 1024;
pub(crate) const MAX_PNG_BASE64: usize = 32 * 1024 * 1024;
const MAX_REPORT_BYTES: usize = 4 * 1024 * 1024;
const SIGNAL_LIMIT: u64 = 64;
static NEXT_PHASE_FILE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShaderMode {
    Stage7,
    Stage71,
    Stage8,
}

pub(crate) struct QaLaunch {
    pub(crate) any_qa: bool,
    shader: Option<ShaderOutput>,
}

struct ShaderOutput {
    mode: ShaderMode,
    argument: String,
    directory: PathBuf,
}

impl QaLaunch {
    pub(crate) fn new(args: &[String]) -> Self {
        let qa_count = args
            .iter()
            .filter(|arg| {
                matches!(
                    arg.as_str(),
                    "--stage7-verify"
                        | "--stage71-verify"
                        | "--stage7-cinema"
                        | "--stage8-verify"
                        | "--stage9-verify"
                        | "--fullscreen-verify"
                        | "--input-verify"
                )
            })
            .count();
        let any_qa = qa_count > 0;
        let mut modes = args.iter().enumerate().filter_map(|(index, arg)| {
            let mode = match arg.as_str() {
                "--stage7-verify" => ShaderMode::Stage7,
                "--stage71-verify" => ShaderMode::Stage71,
                "--stage8-verify" => ShaderMode::Stage8,
                _ => return None,
            };
            Some((index, mode))
        });
        let shader = modes.next().and_then(|(index, mode)| {
            if qa_count != 1 || modes.next().is_some() {
                return None;
            }
            let argument = args.get(index + 1).map_or(".", String::as_str).to_string();
            if argument.starts_with("--") {
                return None;
            }
            let path = Path::new(&argument);
            fs::create_dir_all(path).ok()?;
            let directory = fs::canonicalize(path).ok()?;
            if !directory.is_dir() {
                return None;
            }
            Some(ShaderOutput {
                mode,
                argument,
                directory,
            })
        });
        Self { any_qa, shader }
    }

    fn authorize(&self, label: &str, out_dir: &str) -> Result<&ShaderOutput, String> {
        let output = self
            .shader
            .as_ref()
            .filter(|output| label == "shader-bench" && output.argument == out_dir)
            .ok_or_else(|| "Shader verification I/O is not enabled for this window".to_string())?;
        // Enforce the original canonical destination, not a renderer-supplied
        // path. Refuse a replacement/reparse target rather than following it.
        let current = fs::canonicalize(&output.directory)
            .map_err(|_| "Shader verification output is unavailable".to_string())?;
        if current != output.directory || !current.is_dir() {
            return Err("Shader verification output changed".into());
        }
        Ok(output)
    }

    pub(crate) fn validate_request(&self, label: &str, out_dir: &str) -> Result<(), String> {
        self.authorize(label, out_dir).map(|_| ())
    }

    pub(crate) fn save_png(
        &self,
        label: &str,
        out_dir: &str,
        name: &str,
        bytes: &[u8],
    ) -> Result<(), String> {
        let output = self.authorize(label, out_dir)?;
        if !png_name(output.mode, name)
            || bytes.len() > MAX_PNG_BYTES
            || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        {
            return Err("Invalid shader verification PNG artifact".into());
        }
        write_replace(&output.directory.join(name), bytes)
    }

    pub(crate) fn finish(
        &self,
        label: &str,
        out_dir: &str,
        report: &str,
        name: Option<&str>,
    ) -> Result<(), String> {
        let output = self.authorize(label, out_dir)?;
        let expected = match output.mode {
            ShaderMode::Stage7 => "stage7_verify.json",
            ShaderMode::Stage71 => "stage71_verify.json",
            ShaderMode::Stage8 => "stage8_verify.json",
        };
        if name.unwrap_or("stage7_verify.json") != expected
            || report.len() > MAX_REPORT_BYTES
            || !serde_json::from_str::<serde_json::Value>(report).is_ok_and(|v| v.is_object())
        {
            return Err("Invalid shader verification report".into());
        }
        write_replace(&output.directory.join(expected), report.as_bytes())
    }

    pub(crate) fn write_phase(
        &self,
        label: &str,
        out_dir: &str,
        phase: &str,
    ) -> Result<(), String> {
        let output = self.authorize(label, out_dir)?;
        if !phase_allowed(output.mode, phase) {
            return Err("Invalid shader verification phase".into());
        }
        // Replace the fixed phase marker atomically with a new file rather
        // than opening an existing link/hard link for in-place writing.
        write_replace(
            &output.directory.join("stage71_phase.txt"),
            phase.as_bytes(),
        )
    }

    pub(crate) fn read_signal(&self, label: &str, out_dir: &str) -> Result<String, String> {
        let output = self.authorize(label, out_dir)?;
        if output.mode == ShaderMode::Stage7 {
            return Err("Signals are not used by this verification mode".into());
        }
        let path = output.directory.join("stage71_signal.txt");
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return Ok(String::new());
        };
        if !meta.is_file() || is_reparse(&meta) || meta.len() > SIGNAL_LIMIT {
            return Ok(String::new());
        }
        let Ok(file) = File::open(path) else {
            return Ok(String::new());
        };
        let mut signal = String::new();
        if file
            .take(SIGNAL_LIMIT + 1)
            .read_to_string(&mut signal)
            .is_err()
        {
            return Ok(String::new());
        }
        let signal = signal.trim();
        if signal_allowed(output.mode, signal) {
            Ok(signal.to_string())
        } else {
            Ok(String::new())
        }
    }
}

fn is_reparse(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn write_replace(path: &Path, data: &[u8]) -> Result<(), String> {
    let temp = path.with_file_name(format!(
        ".shader-qa.{}.{}.tmp",
        std::process::id(),
        NEXT_PHASE_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    write_new(&temp, data)?;
    fs::rename(&temp, path).map_err(|_| "Could not replace verification output".to_string())
}

fn write_new(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "Could not create new shader verification output".to_string())?;
    file.write_all(data)
        .map_err(|_| "Could not write shader verification output".to_string())
}

fn png_name(mode: ShaderMode, name: &str) -> bool {
    const KEYS: &[&str] = &[
        "fluidSimulation",
        "liquidChrome",
        "volumetricLightSweep",
        "proceduralGeometryTunnel",
        "holographic",
        "slitScan",
        "pixelSorting",
        "digitalGlitch",
        "shatterCaustics",
        "frostedIridescent",
    ];
    match mode {
        ShaderMode::Stage7 => KEYS
            .iter()
            .enumerate()
            .any(|(id, key)| name == format!("stage7_mode_{id}_{key}.png")),
        ShaderMode::Stage71 => {
            name == "stage71_post_restore_mode0.png"
                || [
                    "baseline",
                    "profile1_bass",
                    "profile2_midhigh",
                    "neutral_ref",
                    "stopped",
                ]
                .iter()
                .any(|kind| {
                    [0, 3]
                        .iter()
                        .any(|id| name == format!("stage71_audio_{kind}_mode{id}.png"))
                })
        }
        ShaderMode::Stage8 => false,
    }
}

fn phase_allowed(mode: ShaderMode, phase: &str) -> bool {
    match mode {
        ShaderMode::Stage7 => false,
        ShaderMode::Stage71 => matches!(
            phase,
            "wait_profile1" | "wait_profile2" | "stopping" | "done"
        ),
        ShaderMode::Stage8 => matches!(
            phase,
            "capture_sheet1"
                | "capture_sheet2"
                | "capture_sheet3"
                | "capture_sheet4"
                | "capture_sheet5"
                | "done"
        ),
    }
}

fn signal_allowed(mode: ShaderMode, signal: &str) -> bool {
    match mode {
        ShaderMode::Stage7 => false,
        ShaderMode::Stage71 => matches!(
            signal,
            "profile1_playing" | "profile1_done" | "profile2_playing" | "profile2_done"
        ),
        ShaderMode::Stage8 => matches!(
            signal,
            "sheet1_ok" | "sheet2_ok" | "sheet3_ok" | "sheet4_ok" | "sheet5_ok"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_app_and_wrong_sender_are_denied() {
        let qa = QaLaunch::new(&["afterglow".into()]);
        assert!(qa.authorize("shader-bench", ".").is_err());
        let qa = QaLaunch::new(&["afterglow".into(), "--stage7-verify".into(), ".".into()]);
        assert!(qa.authorize("studio", ".").is_err());
        assert!(qa.authorize("shader-bench", "../").is_err());
        assert!(qa.authorize("shader-bench", ".").is_ok());
    }

    #[test]
    fn artifact_name_is_exact_and_mode_specific() {
        assert!(png_name(
            ShaderMode::Stage7,
            "stage7_mode_0_fluidSimulation.png"
        ));
        assert!(png_name(
            ShaderMode::Stage71,
            "stage71_audio_baseline_mode3.png"
        ));
        for name in [
            "../stage7_mode_0_fluidSimulation.png",
            "foo\\stage7_mode_0_fluidSimulation.png",
            "stage7_mode_0_fluidSimulation.png:stream",
            "stage7_mode_0_fluidSimulation.exe",
            "stage7_mode_1_fluidSimulation.png",
        ] {
            assert!(!png_name(ShaderMode::Stage7, name));
        }
        assert!(!png_name(
            ShaderMode::Stage8,
            "stage71_post_restore_mode0.png"
        ));
    }

    #[test]
    fn markers_are_exact_and_mode_specific() {
        assert!(phase_allowed(ShaderMode::Stage71, "wait_profile1"));
        assert!(phase_allowed(ShaderMode::Stage8, "capture_sheet5"));
        assert!(!phase_allowed(ShaderMode::Stage7, "done"));
        assert!(!phase_allowed(ShaderMode::Stage8, "wait_profile1"));
        assert!(signal_allowed(ShaderMode::Stage8, "sheet5_ok"));
        assert!(!signal_allowed(ShaderMode::Stage71, "sheet5_ok"));
        assert!(!signal_allowed(ShaderMode::Stage8, "anything else"));
    }
}
