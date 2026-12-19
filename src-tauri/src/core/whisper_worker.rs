use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use serde::Serialize;
use serde_json::Value;

use crate::core::bin_manager::{ffmpeg_command, python_command};
use crate::logger::AppLogger;
use crate::models::{
    apply_low_priority_no_window, CancellationToken, Segment, TranscriptionResult,
    WhisperModelChoice, Word,
};

pub enum WorkerStreamEvent {
    Status {
        progress: f32,
        message: String,
    },
    Info {
        detected_language: Option<String>,
        total_duration: f64,
    },
    Segment {
        segment: Segment,
        progress: f32,
        count: usize,
        current_sec: f64,
        total_dur: f64,
        speed: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Cpu,
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuInfo {
    pub available: bool,
    pub vendor: GpuVendor,
    pub display_label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WhisperProbeResult {
    pub worker_present: bool,
    pub python_ready: bool,
    pub cuda_available: bool,
    pub amd_accel_available: bool,
    pub ffmpeg_available: bool,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FfmpegHwEncoders {
    pub nvenc: bool,
    pub amf: bool,
}

static CACHED_GPU_INFO: OnceLock<GpuInfo> = OnceLock::new();
static CACHED_FFMPEG_ENCODERS: Mutex<Option<FfmpegHwEncoders>> = Mutex::new(None);
static APP_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
static RESOURCE_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn reset_ffmpeg_encoder_cache() {
    if let Ok(mut guard) = CACHED_FFMPEG_ENCODERS.lock() {
        *guard = None;
    }
}

/// Registers Tauri runtime directories (`app_data_dir` and `resource_dir`) once on startup.
pub fn init_runtime_paths(app_data_dir: Option<PathBuf>, resource_dir: Option<PathBuf>) {
    if let Some(dir) = app_data_dir {
        let _ = APP_DATA_DIR.set(dir);
    }
    if let Some(dir) = resource_dir {
        let _ = RESOURCE_DIR.set(dir);
    }
}

pub fn get_app_data_dir() -> Option<PathBuf> {
    APP_DATA_DIR.get().cloned()
}

pub fn get_resource_dir() -> Option<PathBuf> {
    RESOURCE_DIR.get().cloned()
}

/// Returns `true` when `path` is inside Windows `Program Files` or `Program Files (x86)`.
pub fn is_program_files_path(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_ascii_lowercase().replace('/', "\\");
    lower.contains("\\program files\\")
        || lower.contains("\\program files (x86)\\")
        || lower.ends_with("\\program files")
        || lower.ends_with("\\program files (x86)")
}

/// Returns `true` when running from an installed build (e.g. `Program Files` or NSIS `uninstall.exe` present).
pub fn is_installed_app_dir(exe_parent: Option<&Path>) -> bool {
    if let Some(parent) = exe_parent {
        if is_program_files_path(parent) || parent.join("uninstall.exe").exists() {
            return true;
        }
        let lower = parent.to_string_lossy().to_ascii_lowercase().replace('/', "\\");
        let in_cargo_target = lower.contains("\\target\\debug") || lower.contains("\\target\\release");
        if !in_cargo_target
            && (parent.join("_up_").join("workers").exists()
                || parent.join("resources").join("_up_").join("workers").exists())
        {
            return true;
        }
    }
    false
}

fn dir_is_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".write_probe_{}", std::process::id()));
    match std::fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn resolve_project_root() -> PathBuf {
    let candidates = [
        PathBuf::from("."),
        PathBuf::from(".."),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".."),
    ];
    for candidate in &candidates {
        if candidate.join("workers").join("transcribe_worker.py").exists() {
            return candidate.canonicalize().unwrap_or_else(|_| candidate.clone());
        }
    }
    PathBuf::from(".")
}

/// Resolves a bundled resource file (`../workers/*.py`, `../requirements.txt`) in installed builds
/// (checking `resource_dir/_up_`, `resource_dir`, `exe_parent`), falling back to the dev project root.
pub fn resolve_resource_file_with(
    rel_parts: &[&str],
    resource_dir: Option<&Path>,
    exe_parent: Option<&Path>,
) -> PathBuf {
    let mut rel = PathBuf::new();
    for part in rel_parts {
        rel.push(part);
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(res) = resource_dir {
        candidates.push(res.join("_up_").join(&rel));
        candidates.push(res.join(&rel));
    }
    if let Some(exe) = exe_parent {
        candidates.push(exe.join("_up_").join(&rel));
        candidates.push(exe.join(&rel));
        candidates.push(exe.join("resources").join("_up_").join(&rel));
        candidates.push(exe.join("resources").join(&rel));
    }
    candidates.push(PathBuf::from(".").join(&rel));
    candidates.push(PathBuf::from("..").join(&rel));
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join(&rel));

    for candidate in &candidates {
        if candidate.exists() {
            return candidate.clone();
        }
    }

    if let Some(res) = resource_dir {
        return res.join("_up_").join(&rel);
    }
    PathBuf::from(".").join(&rel)
}

fn resolve_resource_file(rel_parts: &[&str]) -> PathBuf {
    let res = get_resource_dir();
    let exe_parent = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    resolve_resource_file_with(rel_parts, res.as_deref(), exe_parent.as_deref())
}

pub fn resolve_worker_script() -> PathBuf {
    resolve_resource_file(&["workers", "transcribe_worker.py"])
}

pub fn resolve_peak_analyzer_script() -> PathBuf {
    resolve_resource_file(&["workers", "peak_analyzer.py"])
}

pub fn resolve_speaker_brain_script() -> PathBuf {
    resolve_resource_file(&["workers", "speaker_brain.py"])
}

pub fn resolve_requirements_txt() -> PathBuf {
    resolve_resource_file(&["requirements.txt"])
}

/// Resolves the bundled `fonts/` directory containing static `Inter-*.ttf` files.
pub fn resolve_fonts_dir_with(
    resource_dir: Option<&Path>,
    exe_parent: Option<&Path>,
) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(res) = resource_dir {
        candidates.push(res.join("fonts"));
        candidates.push(res.join("_up_").join("fonts"));
    }
    if let Some(exe) = exe_parent {
        candidates.push(exe.join("fonts"));
        candidates.push(exe.join("resources").join("fonts"));
        candidates.push(exe.join("_up_").join("fonts"));
        candidates.push(exe.join("resources").join("_up_").join("fonts"));
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fonts"));
    candidates.push(PathBuf::from("src-tauri").join("fonts"));
    candidates.push(PathBuf::from("fonts"));
    candidates.push(PathBuf::from("..").join("src-tauri").join("fonts"));

    for dir in candidates {
        if dir.is_dir() && dir.join("Inter-Regular.ttf").is_file() {
            return Some(dir);
        }
    }
    None
}

pub fn resolve_fonts_dir() -> Option<PathBuf> {
    let res = get_resource_dir();
    let exe_parent = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    resolve_fonts_dir_with(res.as_deref(), exe_parent.as_deref())
}

/// Resolves the writable `data/` directory, defaulting to `app_data_dir()/data` when installed
/// (e.g. under `C:\Program Files\`) so UAC permissions never block writes.
pub fn resolve_data_dir() -> PathBuf {
    let exe_parent = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let app_data = get_app_data_dir();

    if is_installed_app_dir(exe_parent.as_deref()) {
        if let Some(ref d) = app_data {
            let data = d.join("data");
            let _ = std::fs::create_dir_all(&data);
            return data;
        }
    }

    let dev_data = resolve_project_root().join("data");
    if !is_program_files_path(&dev_data) && dir_is_writable(&dev_data) {
        return dev_data;
    }

    if let Some(d) = app_data {
        let data = d.join("data");
        let _ = std::fs::create_dir_all(&data);
        return data;
    }

    dev_data
}

pub fn resolve_models_dir() -> PathBuf {
    let dir = resolve_data_dir().join("models");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn resolve_session_cache_dir() -> PathBuf {
    resolve_data_dir().join("session_cache")
}

pub fn resolve_crash_log_path() -> PathBuf {
    resolve_data_dir().join("crash.log")
}

fn parse_nvidia_smi_output(stdout: &str) -> Option<GpuInfo> {
    let first_line = stdout.lines().find(|l| !l.trim().is_empty())?;
    let mut parts = first_line.split(',').map(|p| p.trim());
    let raw_name = parts.next().unwrap_or("NVIDIA GPU");
    let short_name = raw_name
        .strip_prefix("NVIDIA GeForce ")
        .or_else(|| raw_name.strip_prefix("NVIDIA "))
        .unwrap_or(raw_name);
    let vram_str = parts
        .next()
        .and_then(|m| m.parse::<f64>().ok())
        .map(|mb| {
            let gb = mb / 1024.0;
            if (gb - gb.round()).abs() < 0.05 {
                format!(" ({:.0}GB VRAM)", gb.round())
            } else {
                format!(" ({:.1}GB VRAM)", gb)
            }
        })
        .unwrap_or_default();

    Some(GpuInfo {
        available: true,
        vendor: GpuVendor::Nvidia,
        display_label: format!("{}{}", short_name, vram_str),
    })
}

fn classify_adapter_name(name: &str) -> Option<GpuVendor> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("nvidia") || lower.contains("geforce") || lower.contains("quadro") || lower.contains("rtx") {
        Some(GpuVendor::Nvidia)
    } else if lower.contains("amd") || lower.contains("radeon") {
        Some(GpuVendor::Amd)
    } else {
        None
    }
}

fn detect_system_gpu_uncached() -> GpuInfo {
    // 1. Probe NVIDIA GPU via nvidia-smi
    let mut cmd = Command::new("nvidia-smi");
    cmd.args([
        "--query-gpu=name,memory.total",
        "--format=csv,noheader,nounits",
    ]);
    apply_low_priority_no_window(&mut cmd);

    if let Ok(output) = cmd.output() {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if let Some(info) = parse_nvidia_smi_output(&stdout) {
                return info;
            }
        }
    }

    // 2. Probe Windows WMI/CIM adapters (detects AMD Radeon or NVIDIA without nvidia-smi)
    #[cfg(windows)]
    {
        let mut ps_cmd = Command::new("powershell");
        ps_cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-CimInstance Win32_VideoController | Select-Object -ExpandProperty Name",
        ]);
        apply_low_priority_no_window(&mut ps_cmd);
        if let Ok(output) = ps_cmd.output() {
            if output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let mut amd_name: Option<String> = None;
                for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
                    match classify_adapter_name(line) {
                        Some(GpuVendor::Nvidia) => {
                            return GpuInfo {
                                available: true,
                                vendor: GpuVendor::Nvidia,
                                display_label: line.to_string(),
                            };
                        }
                        Some(GpuVendor::Amd) if amd_name.is_none() => {
                            amd_name = Some(line.to_string());
                        }
                        _ => {}
                    }
                }
                if let Some(name) = amd_name {
                    return GpuInfo {
                        available: true,
                        vendor: GpuVendor::Amd,
                        display_label: name,
                    };
                }
            }
        }
    }

    // 3. Probe Linux ROCm / DRM vendor IDs
    #[cfg(not(windows))]
    {
        let mut rocm_cmd = Command::new("rocm-smi");
        rocm_cmd.arg("--showproductname");
        apply_low_priority_no_window(&mut rocm_cmd);
        if let Ok(out) = rocm_cmd.output() {
            if out.status.success() {
                return GpuInfo {
                    available: true,
                    vendor: GpuVendor::Amd,
                    display_label: "AMD Radeon (ROCm)".to_string(),
                };
            }
        }
        if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
            for entry in entries.flatten() {
                let vendor_path = entry.path().join("device/vendor");
                if let Ok(vendor) = std::fs::read_to_string(vendor_path) {
                    let v = vendor.trim().to_ascii_lowercase();
                    if v == "0x1002" {
                        return GpuInfo {
                            available: true,
                            vendor: GpuVendor::Amd,
                            display_label: "AMD Radeon GPU".to_string(),
                        };
                    }
                }
            }
        }
    }

    GpuInfo {
        available: false,
        vendor: GpuVendor::Cpu,
        display_label: "CPU Mode".to_string(),
    }
}

/// Probes GPU vendor (NVIDIA, AMD, or CPU fallback) and caches the result.
pub fn probe_gpu_status() -> GpuInfo {
    CACHED_GPU_INFO.get_or_init(detect_system_gpu_uncached).clone()
}

/// Probes available FFmpeg hardware H.264 encoders (`h264_nvenc`, `h264_amf`).
pub fn probe_ffmpeg_hw_encoders() -> FfmpegHwEncoders {
    if let Ok(guard) = CACHED_FFMPEG_ENCODERS.lock() {
        if let Some(cached) = *guard {
            return cached;
        }
    }

    let mut cmd = ffmpeg_command();
    cmd.args(["-hide_banner", "-encoders"]);
    apply_low_priority_no_window(&mut cmd);
    if let Ok(output) = cmd.output() {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout);
            let detected = FfmpegHwEncoders {
                nvenc: text.contains("h264_nvenc"),
                amf: text.contains("h264_amf"),
            };
            if let Ok(mut guard) = CACHED_FFMPEG_ENCODERS.lock() {
                *guard = Some(detected);
            }
            return detected;
        }
    }
    FfmpegHwEncoders::default()
}

/// Probes local worker script, FFmpeg, and Python acceleration backends (CUDA, ROCm, DirectML, Vulkan, CPU).
pub fn probe_whisper_status() -> WhisperProbeResult {
    let worker_present = resolve_worker_script().exists();

    let mut ffmpeg_cmd = ffmpeg_command();
    ffmpeg_cmd.arg("-version");
    apply_low_priority_no_window(&mut ffmpeg_cmd);
    let ffmpeg_available = ffmpeg_cmd
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    let probe_py = r#"
import importlib.util, json
res = {"ready": False, "cuda": False, "amd": False}
has_fw = importlib.util.find_spec("faster_whisper") is not None
has_ow = importlib.util.find_spec("whisper") is not None
has_ort = importlib.util.find_spec("onnxruntime") is not None
res["ready"] = has_fw or has_ow or has_ort
if has_fw:
    try:
        import ctranslate2
        res["cuda"] = ctranslate2.get_cuda_device_count() > 0
    except Exception:
        pass
try:
    import torch
    if getattr(torch.version, "hip", None) is not None and torch.cuda.is_available():
        res["amd"] = True
except Exception:
    pass
if has_ort and not res["amd"]:
    try:
        import onnxruntime as ort
        if "DmlExecutionProvider" in ort.get_available_providers():
            res["amd"] = True
    except Exception:
        pass
if importlib.util.find_spec("torch_directml") is not None:
    res["amd"] = True
print(json.dumps(res))
"#;

    let mut py_cmd = python_command();
    py_cmd.args(["-c", probe_py]);
    apply_low_priority_no_window(&mut py_cmd);

    let (python_ready, cuda_available, amd_accel_available) = match py_cmd.output() {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            if let Ok(val) = serde_json::from_str::<Value>(stdout.trim()) {
                (
                    val["ready"].as_bool().unwrap_or(false),
                    val["cuda"].as_bool().unwrap_or(false),
                    val["amd"].as_bool().unwrap_or(false),
                )
            } else {
                (false, false, false)
            }
        }
        _ => (false, false, false),
    };

    let gpu = probe_gpu_status();
    let summary = if !worker_present {
        "Worker script missing".to_string()
    } else if !python_ready {
        "Python transcription engine missing".to_string()
    } else if !ffmpeg_available {
        "FFmpeg missing from PATH".to_string()
    } else if cuda_available {
        "NVIDIA CUDA Ready".to_string()
    } else if gpu.vendor == GpuVendor::Amd && amd_accel_available {
        "AMD GPU Acceleration Ready".to_string()
    } else if gpu.vendor == GpuVendor::Amd {
        "AMD AMF Video + CPU Whisper Ready".to_string()
    } else {
        "CPU Mode Ready".to_string()
    };

    WhisperProbeResult {
        worker_present,
        python_ready,
        cuda_available,
        amd_accel_available,
        ffmpeg_available,
        summary,
    }
}

pub struct WhisperWorkerRunner;

impl WhisperWorkerRunner {
    pub fn new() -> Self {
        Self
    }

    pub fn transcribe<F>(
        &self,
        audio_path: &Path,
        model_choice: &WhisperModelChoice,
        language: &str,
        output_dir: &Path,
        cancel_token: &Arc<CancellationToken>,
        mut on_event: F,
    ) -> Result<TranscriptionResult, String>
    where
        F: FnMut(WorkerStreamEvent) + Send + 'static,
    {
        if cancel_token.is_cancelled() {
            return Err("Cancelled by user".to_string());
        }

        let stem = audio_path.file_stem().and_then(|s| s.to_str()).unwrap_or("audio");
        let json_output_path = output_dir.join(format!("{}_transcript.json", stem));

        let worker_script = resolve_worker_script();
        if !worker_script.exists() {
            return Err(format!("Worker script not found at: {}", worker_script.display()));
        }

        let gpu = probe_gpu_status();
        let device_arg = match gpu.vendor {
            GpuVendor::Nvidia => "cuda",
            GpuVendor::Amd => "amd",
            GpuVendor::Cpu => "cpu",
        };

        on_event(WorkerStreamEvent::Status {
            progress: 0.0,
            message: format!("Loading Whisper {} (<=7GB VRAM)...", model_choice.model_name()),
        });

        let lang_arg = match language.trim().to_ascii_lowercase().as_str() {
            "hinglish" => "hinglish",
            "hi" | "hindi" => "hi",
            _ => "en",
        };

        let mut cmd = python_command();
        cmd.arg("-u")
            .arg(&worker_script)
            .arg("--audio")
            .arg(audio_path)
            .arg("--model")
            .arg(model_choice.model_name())
            .arg("--output")
            .arg(&json_output_path)
            .args([
                "--device",
                device_arg,
                "--compute_type",
                "int8_float16",
                "--batch_size",
                "8",
                "--language",
                lang_arg,
                "--word_timestamps",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        AppLogger::emit_cmd_line(
            "CMD",
            "info",
            format!(
                "python -u \"{}\" --audio \"{}\" --model {} --device {} --compute_type int8_float16 --batch_size 8 --language {} --word_timestamps",
                worker_script.display(),
                audio_path.display(),
                model_choice.model_name(),
                device_arg,
                lang_arg
            ),
        );
        apply_low_priority_no_window(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn Whisper worker process: {}. Is Python in PATH?", e))?;

        cancel_token.set_child_pid(Some(child.id()));

        let stdout = child.stdout.take().ok_or_else(|| "Failed to capture worker stdout".to_string())?;
        let stderr_pipe = child.stderr.take();

        let stderr_handle = thread::spawn(move || {
            let mut buf = String::new();
            if let Some(s) = stderr_pipe {
                let err_reader = BufReader::new(s);
                for line in err_reader.lines().map_while(Result::ok) {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        AppLogger::emit_cmd_line("WHISPER", "stderr", trimmed);
                        if !buf.is_empty() {
                            buf.push('\n');
                        }
                        buf.push_str(trimmed);
                    }
                }
            }
            buf
        });

        let reader = BufReader::new(stdout);
        let mut streamed_segments: Vec<Segment> = Vec::new();
        let mut seen_seg_keys: HashSet<(usize, String)> = HashSet::new();
        let mut detected_language: Option<String> = None;
        let mut total_duration: f64 = 0.0;
        let mut max_progress_pct: f32 = 0.0;
        let mut last_logged_milestone: i32 = 0;

        for line in reader.lines() {
            if cancel_token.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                cancel_token.set_child_pid(None);
                let _ = stderr_handle.join();
                return Err("Cancelled by user".to_string());
            }

            if let Ok(line_str) = line {
                let trimmed = line_str.trim();
                if trimmed.is_empty() {
                    continue;
                }

                if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                    let msg_type = val["type"].as_str().unwrap_or("");
                    match msg_type {
                        "status" => {
                            let msg = val["message"].as_str().unwrap_or("");
                            AppLogger::emit_cmd_line("WHISPER", "stdout", msg);
                            if msg.starts_with("Startup CUDA check:") || msg.starts_with("Engine ready:") {
                                AppLogger::info(msg);
                            }
                            on_event(WorkerStreamEvent::Status {
                                progress: max_progress_pct,
                                message: msg.to_string(),
                            });
                        }
                        "info" => {
                            detected_language = val["detected_language"].as_str().map(|s| s.to_string());
                            total_duration = val["duration"].as_f64().unwrap_or(0.0);
                            let dev = val["active_device"].as_str().unwrap_or("unknown");
                            let ct = val["compute_type"].as_str().unwrap_or("unknown");
                            AppLogger::emit_cmd_line(
                                "WHISPER",
                                "stdout",
                                format!(
                                    "Detected language={:?}, duration={:.1}s, device={}, compute_type={}",
                                    detected_language, total_duration, dev, ct
                                ),
                            );
                            on_event(WorkerStreamEvent::Info {
                                detected_language: detected_language.clone(),
                                total_duration,
                            });
                        }
                        "segment" => {
                            let words: Vec<Word> = serde_json::from_value(val["words"].clone()).unwrap_or_default();
                            let seg = Segment {
                                id: val["id"].as_u64().unwrap_or((streamed_segments.len() + 1) as u64) as usize,
                                start: val["start"].as_f64().unwrap_or(0.0),
                                end: val["end"].as_f64().unwrap_or(0.0),
                                start_formatted: val["start_formatted"].as_str().unwrap_or("00:00:00").to_string(),
                                end_formatted: val["end_formatted"].as_str().unwrap_or("00:00:00").to_string(),
                                text: val["text"].as_str().unwrap_or("").to_string(),
                                words,
                                is_streamer: val["is_streamer"].as_bool(),
                                streamer_score: val["streamer_score"].as_f64().map(|v| v as f32),
                            };

                            let dedupe_key = (seg.id, format!("{:.2}:{:.2}:{}", seg.start, seg.end, seg.text));
                            if !seen_seg_keys.insert(dedupe_key) {
                                continue;
                            }
                            if let Some(prev) = streamed_segments.last() {
                                if prev.text == seg.text && (prev.start - seg.start).abs() < 0.25 {
                                    continue;
                                }
                            }

                            streamed_segments.push(seg.clone());

                            let current_sec = val["current_sec"].as_f64().unwrap_or(seg.end);
                            let total_dur = val["total_duration"].as_f64().unwrap_or(total_duration);
                            let computed_pct = if total_dur > 0.0 {
                                ((current_sec / total_dur) * 100.0).clamp(0.0, 100.0) as f32
                            } else {
                                val["progress_pct"].as_f64().unwrap_or(0.0).clamp(0.0, 100.0) as f32
                            };
                            max_progress_pct = max_progress_pct.max(computed_pct);
                            let speed = val["speed_factor"].as_f64().unwrap_or(0.0);

                            let milestone = ((max_progress_pct / 10.0).floor() as i32) * 10;
                            if milestone >= 10 && milestone > last_logged_milestone {
                                last_logged_milestone = milestone;
                                AppLogger::emit_cmd_line(
                                    "WHISPER",
                                    "stdout",
                                    format!(
                                        "Transcription progress: {}% ({} segments{})",
                                        milestone,
                                        streamed_segments.len(),
                                        if speed > 0.1 {
                                            format!(", {:.1}x", speed)
                                        } else {
                                            String::new()
                                        }
                                    ),
                                );
                            }

                            on_event(WorkerStreamEvent::Segment {
                                segment: seg,
                                progress: max_progress_pct,
                                count: streamed_segments.len(),
                                current_sec,
                                total_dur,
                                speed,
                            });
                        }
                        "warning" => {
                            let msg = val["message"].as_str().unwrap_or("");
                            AppLogger::warn(msg);
                            AppLogger::emit_cmd_line("WHISPER", "warn", msg);
                            on_event(WorkerStreamEvent::Status {
                                progress: max_progress_pct,
                                message: format!("Notice: {}", msg),
                            });
                        }
                        "cuda_fallback" => {
                            let msg = val["message"].as_str().unwrap_or("CUDA fallback triggered");
                            AppLogger::error(msg, None);
                            AppLogger::emit_cmd_line("WHISPER", "error", msg);
                            on_event(WorkerStreamEvent::Status {
                                progress: max_progress_pct,
                                message: msg.to_string(),
                            });
                        }
                        "error" => {
                            let msg = val["message"].as_str().unwrap_or("Unknown worker error").to_string();
                            AppLogger::error(&msg, None);
                            AppLogger::emit_cmd_line("WHISPER", "error", &msg);
                            let _ = child.kill();
                            let _ = child.wait();
                            cancel_token.set_child_pid(None);
                            let _ = stderr_handle.join();
                            return Err(format!("Whisper worker error: {}", msg));
                        }
                        _ => {}
                    }
                } else {
                    AppLogger::emit_cmd_line("WHISPER", "stdout", trimmed);
                }
            }
        }

        let status = child.wait().map_err(|e| format!("Failed to wait for Whisper worker: {}", e))?;
        cancel_token.set_child_pid(None);
        let stderr_text = stderr_handle.join().unwrap_or_default();

        if cancel_token.is_cancelled() {
            return Err("Cancelled by user".to_string());
        }

        if !status.success() {
            let details = stderr_text.trim();
            if details.is_empty() {
                return Err("Whisper worker exited with non-zero exit code.".to_string());
            } else {
                return Err(format!("Whisper worker failed: {}", details));
            }
        }

        if !json_output_path.exists() {
            return Err(format!("Expected transcript JSON not found at: {}", json_output_path.display()));
        }

        let file_content = std::fs::read_to_string(&json_output_path)
            .map_err(|e| format!("Failed to read transcript JSON: {}", e))?;

        let result: Value = serde_json::from_str(&file_content)
            .map_err(|e| format!("Failed to deserialize transcript JSON: {}", e))?;

        let final_total_duration = result["total_duration"].as_f64().unwrap_or(total_duration);
        let formatted_duration = result["formatted_duration"].as_str().unwrap_or("00:00:00").to_string();
        let final_detected_language = result["detected_language"]
            .as_str()
            .map(|s| s.to_string())
            .or(detected_language);

        let mut segments: Vec<Segment> = Vec::new();
        if let Some(arr) = result["segments"].as_array() {
            for item in arr {
                if let Ok(seg) = serde_json::from_value::<Segment>(item.clone()) {
                    segments.push(seg);
                }
            }
        }
        if segments.is_empty() {
            segments = streamed_segments;
        }

        let final_count = segments.len();
        on_event(WorkerStreamEvent::Status {
            progress: 100.0,
            message: format!("Transcribed {} segments. GPU VRAM released.", final_count),
        });

        Ok(TranscriptionResult {
            audio_file: audio_path.to_str().unwrap_or("").to_string(),
            detected_language: final_detected_language,
            total_duration: final_total_duration,
            formatted_duration,
            segments_count: final_count,
            segments,
        })
    }
}

pub struct SpeakerBrainOutcome {
    pub segments: Vec<Segment>,
    pub streamer_segments: usize,
    pub total_segments: usize,
    pub provider: String,
    pub used_onnx: bool,
}

pub struct SpeakerBrainRunner;

impl SpeakerBrainRunner {
    pub fn new() -> Self {
        Self
    }

    #[allow(clippy::too_many_arguments)]
    pub fn analyze<F>(
        &self,
        audio_path: &Path,
        transcript_json_path: &Path,
        channel_id: Option<&str>,
        channel_name: Option<&str>,
        voiceprints_dir: &Path,
        lock_range: Option<(f64, f64)>,
        cancel_token: Option<&Arc<CancellationToken>>,
        mut on_status: F,
    ) -> Result<SpeakerBrainOutcome, String>
    where
        F: FnMut(String),
    {
        if cancel_token.is_some_and(|t| t.is_cancelled()) {
            return Err("Cancelled by user".to_string());
        }

        let script = resolve_speaker_brain_script();
        if !script.exists() {
            return Err(format!("Speaker brain script not found at: {}", script.display()));
        }

        let mut cmd = python_command();
        cmd.arg("-u")
            .arg(&script)
            .arg("--audio")
            .arg(audio_path)
            .arg("--transcript")
            .arg(transcript_json_path)
            .arg("--voiceprints_dir")
            .arg(voiceprints_dir);

        if let Some(cid) = channel_id.map(str::trim).filter(|s| !s.is_empty()) {
            cmd.arg("--channel_id").arg(cid);
        }
        if let Some(cname) = channel_name.map(str::trim).filter(|s| !s.is_empty()) {
            cmd.arg("--channel_name").arg(cname);
        }
        if let Some((ls, le)) = lock_range {
            cmd.arg("--lock_start").arg(format!("{:.3}", ls));
            cmd.arg("--lock_end").arg(format!("{:.3}", le));
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        AppLogger::emit_cmd_line(
            "CMD",
            "info",
            format!(
                "python -u \"{}\" --audio \"{}\" --transcript \"{}\" --channel_id \"{}\"{}",
                script.display(),
                audio_path.display(),
                transcript_json_path.display(),
                channel_id.unwrap_or(""),
                lock_range
                    .map(|(s, e)| format!(" --lock_start {:.1} --lock_end {:.1}", s, e))
                    .unwrap_or_default()
            ),
        );
        apply_low_priority_no_window(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn speaker brain worker: {}", e))?;
        if let Some(tok) = cancel_token {
            tok.set_child_pid(Some(child.id()));
        }

        let stdout = child.stdout.take().ok_or_else(|| "Failed to capture speaker brain stdout".to_string())?;
        let stderr_pipe = child.stderr.take();
        let stderr_handle = thread::spawn(move || {
            let mut buf = String::new();
            if let Some(s) = stderr_pipe {
                for line in BufReader::new(s).lines().map_while(Result::ok) {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        AppLogger::emit_cmd_line("SPEAKER", "stderr", trimmed);
                        if !buf.is_empty() {
                            buf.push('\n');
                        }
                        buf.push_str(trimmed);
                    }
                }
            }
            buf
        });

        let mut streamer_segments = 0usize;
        let mut total_segments = 0usize;
        let mut used_onnx = false;
        let mut provider = "none".to_string();

        for line in BufReader::new(stdout).lines() {
            if cancel_token.is_some_and(|t| t.is_cancelled()) {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(tok) = cancel_token {
                    tok.set_child_pid(None);
                }
                let _ = stderr_handle.join();
                return Err("Cancelled by user".to_string());
            }
            if let Ok(line_str) = line {
                let trimmed = line_str.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                    match val["type"].as_str().unwrap_or("") {
                        "status" => {
                            let msg = val["message"].as_str().unwrap_or("");
                            AppLogger::emit_cmd_line("SPEAKER", "stdout", msg);
                            on_status(msg.to_string());
                        }
                        "warning" => {
                            let msg = val["message"].as_str().unwrap_or("");
                            AppLogger::warn(msg);
                            AppLogger::emit_cmd_line("SPEAKER", "warn", msg);
                        }
                        "done" => {
                            streamer_segments = val["streamer_segments"].as_u64().unwrap_or(0) as usize;
                            total_segments = val["total_segments"].as_u64().unwrap_or(0) as usize;
                            used_onnx = val["used_onnx"].as_bool().unwrap_or(false);
                            provider = val["provider"].as_str().unwrap_or("none").to_string();
                        }
                        "error" => {
                            let msg = val["message"].as_str().unwrap_or("Speaker brain error").to_string();
                            let _ = child.kill();
                            let _ = child.wait();
                            if let Some(tok) = cancel_token {
                                tok.set_child_pid(None);
                            }
                            let _ = stderr_handle.join();
                            return Err(msg);
                        }
                        _ => {}
                    }
                }
            }
        }

        let status = child.wait().map_err(|e| format!("Failed waiting for speaker brain: {}", e))?;
        if let Some(tok) = cancel_token {
            tok.set_child_pid(None);
        }
        let stderr_text = stderr_handle.join().unwrap_or_default();
        if !status.success() {
            return Err(format!("Speaker brain exited with error: {}", stderr_text.trim()));
        }

        let file_content = std::fs::read_to_string(transcript_json_path)
            .map_err(|e| format!("Failed to read updated transcript JSON: {}", e))?;
        let parsed: Value = serde_json::from_str(&file_content)
            .map_err(|e| format!("Failed to parse updated transcript JSON: {}", e))?;

        let mut segments = Vec::new();
        if let Some(arr) = parsed["segments"].as_array() {
            for item in arr {
                if let Ok(seg) = serde_json::from_value::<Segment>(item.clone()) {
                    segments.push(seg);
                }
            }
        }
        if total_segments == 0 {
            total_segments = segments.len();
        }

        Ok(SpeakerBrainOutcome {
            segments,
            streamer_segments,
            total_segments,
            provider,
            used_onnx,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gpu_vendor_classification() {
        assert_eq!(classify_adapter_name("NVIDIA GeForce RTX 3070"), Some(GpuVendor::Nvidia));
        assert_eq!(classify_adapter_name("AMD Radeon RX 7800 XT"), Some(GpuVendor::Amd));
        assert_eq!(classify_adapter_name("Radeon RX 6700 XT"), Some(GpuVendor::Amd));
        assert_eq!(classify_adapter_name("Microsoft Basic Display Adapter"), None);
    }

    #[test]
    fn test_parse_nvidia_smi() {
        let info = parse_nvidia_smi_output("NVIDIA GeForce RTX 3070, 8192\n").unwrap();
        assert!(info.available);
        assert_eq!(info.vendor, GpuVendor::Nvidia);
        assert_eq!(info.display_label, "RTX 3070 (8GB VRAM)");
    }

    #[test]
    fn test_is_program_files_path() {
        assert!(is_program_files_path(Path::new(
            r"C:\Program Files\AI YouTube Cliper"
        )));
        assert!(is_program_files_path(Path::new(
            r"C:\Program Files (x86)\AI YouTube Cliper"
        )));
        assert!(!is_program_files_path(Path::new(
            r"C:\Users\alice\AppData\Roaming\com.aiyoutubecliper.app"
        )));
    }

    #[test]
    fn test_resolve_resource_file_with_tauri_up_and_direct() {
        let tmp = std::env::temp_dir().join(format!("ytt_res_test_{}", std::process::id()));
        let res_up = tmp.join("res_up");
        let up_workers = res_up.join("_up_").join("workers");
        std::fs::create_dir_all(&up_workers).unwrap();
        let worker_up = up_workers.join("transcribe_worker.py");
        let req_up = res_up.join("_up_").join("requirements.txt");
        std::fs::write(&worker_up, b"# worker").unwrap();
        std::fs::write(&req_up, b"faster-whisper\n").unwrap();

        assert_eq!(
            resolve_resource_file_with(&["workers", "transcribe_worker.py"], Some(&res_up), None),
            worker_up
        );
        assert_eq!(
            resolve_resource_file_with(&["requirements.txt"], Some(&res_up), None),
            req_up
        );

        let res_direct = tmp.join("res_direct");
        let direct_workers = res_direct.join("workers");
        std::fs::create_dir_all(&direct_workers).unwrap();
        let worker_direct = direct_workers.join("peak_analyzer.py");
        std::fs::write(&worker_direct, b"# peak").unwrap();
        assert_eq!(
            resolve_resource_file_with(&["workers", "peak_analyzer.py"], Some(&res_direct), None),
            worker_direct
        );

        let res_fonts = tmp.join("res_fonts");
        let fonts_dir = res_fonts.join("fonts");
        std::fs::create_dir_all(&fonts_dir).unwrap();
        std::fs::write(fonts_dir.join("Inter-Regular.ttf"), b"ttf").unwrap();
        assert_eq!(
            resolve_fonts_dir_with(Some(&res_fonts), None),
            Some(fonts_dir)
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
