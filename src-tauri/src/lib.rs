mod core;
mod logger;
mod media_server;
mod models;

use std::backtrace::Backtrace;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use arboard::Clipboard;
use chrono::Local;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

use core::audio_dsp::AudioDspAnalyzer;
use core::bin_manager::{
    current_setup_status, init_bin_dir, is_setup_in_progress, resolve_ffprobe,
    start_background_tool_setup, wait_for_setup, ToolsSetupProgressPayload,
};
use core::clip_exporter::{export_clip_video, export_semaphore, extract_clip_frame_preview};
use core::clip_scorer::{
    convert_segments_to_hinglish, find_more_clip_candidates, generate_clip_candidates,
};
use core::downloader::{AppUpdateReport, Downloader, YtdlpProgressUpdate};
use core::exporter::Exporter;
use core::library::{
    delete_session, delete_session_audio, extract_youtube_video_id, find_existing_session,
    find_session_audio_file, list_library, load_session_by_id, resolve_source_identity,
    resolve_voiceprints_dir, save_session, update_session_clips, update_session_reprocessed,
    update_session_thumbnail, validate_session_id, write_session_custom_clips, SourceIdentity,
};
use core::whisper_worker::{
    init_runtime_paths, is_installed_app_dir, probe_gpu_status, probe_whisper_status,
    resolve_crash_log_path, resolve_data_dir, resolve_session_cache_dir, GpuInfo, GpuVendor,
    SpeakerBrainRunner, WhisperProbeResult, WhisperWorkerRunner, WorkerStreamEvent,
};

/// Paste your GitHub repository ("owner/repo" or "https://github.com/owner/repo")
/// to enable one-click App Release checks alongside yt-dlp updates.
pub const APP_UPDATE_GITHUB_REPO: &str = "MrRuster/Ai-Youtube-Clipper";
use logger::{AppLogger, CmdLogLinePayload, LogEntry};
use media_server::MediaServer;
use models::{
    format_duration_mmss_tenths, format_file_size, format_seconds, AudioPeak, CancellationToken,
    CaptionStyleConfig, ClipAspectRatio, ClipCandidate, ClipFramePreview, CustomCaptionCue,
    DownloadProgressPayload, DownloadStatus, LibraryMeta, LibraryOverview, ProcessingTiming,
    SavedCustomClip, Segment, WebcamCropRect, WebcamPosition, WhisperModelChoice,
};

pub struct AppState {
    pub cancel_token: Mutex<Option<Arc<CancellationToken>>>,
    pub current_run_id: AtomicU64,
    pub is_processing: AtomicBool,
    pub media_server: MediaServer,
    pub library_dir: Mutex<PathBuf>,
    pub current_session_id: Mutex<Option<String>>,
    pub channel_id: Mutex<Option<String>>,
    pub audio_path: Mutex<Option<PathBuf>>,
    pub video_path: Mutex<Option<PathBuf>>,
    pub source_url: Mutex<Option<String>>,
    pub segments: Mutex<Vec<Segment>>,
    pub peaks: Mutex<Vec<AudioPeak>>,
    pub clips: Mutex<Vec<ClipCandidate>>,
    pub video_title: Mutex<String>,
    pub detected_language: Mutex<Option<String>>,
    pub selected_language: Mutex<Option<String>>,
    pub total_duration: Mutex<f64>,
}

impl Default for AppState {
    fn default() -> Self {
        let fallback_lib = resolve_data_dir().join("library");
        Self {
            cancel_token: Mutex::new(None),
            current_run_id: AtomicU64::new(0),
            is_processing: AtomicBool::new(false),
            media_server: MediaServer::start(),
            library_dir: Mutex::new(fallback_lib),
            current_session_id: Mutex::new(None),
            channel_id: Mutex::new(None),
            audio_path: Mutex::new(None),
            video_path: Mutex::new(None),
            source_url: Mutex::new(None),
            segments: Mutex::new(Vec::new()),
            peaks: Mutex::new(Vec::new()),
            clips: Mutex::new(Vec::new()),
            video_title: Mutex::new(String::new()),
            detected_language: Mutex::new(None),
            selected_language: Mutex::new(None),
            total_duration: Mutex::new(0.0),
        }
    }
}

fn normalize_language_mode(raw: Option<&str>) -> String {
    match raw.map(str::trim).unwrap_or("").to_ascii_lowercase().as_str() {
        "hinglish" => "hinglish".to_string(),
        "hi" | "hindi" => "hi".to_string(),
        _ => "en".to_string(),
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        if let Ok(guard) = self.cancel_token.lock() {
            if let Some(token) = guard.as_ref() {
                token.cancel();
            }
        }
    }
}

fn append_crash_log(kind: &str, message: &str, details: &str) {
    let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string();
    let log_path = resolve_crash_log_path();
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&log_path) {
        let _ = writeln!(
            file,
            "=== [{}] [{}] ===\n{}\n{}\n",
            timestamp, kind, message, details
        );
    }
}

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        let location = panic_info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        let payload = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "Unknown panic payload".to_string()
        };
        let backtrace = Backtrace::force_capture();
        let msg = format!("Rust panic at {}: {}", location, payload);
        let details = format!("{}", backtrace);
        append_crash_log("RUST_PANIC", &msg, &details);
        AppLogger::crash(msg, Some(details));
        default_hook(panic_info);
    }));
}

#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentProbe {
    pub gpu: GpuInfo,
    pub whisper: WhisperProbeResult,
    pub ready: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalMediaMeta {
    pub path: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub size_formatted: String,
    pub duration: f64,
    pub is_video: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LogsResponse {
    pub entries: Vec<LogEntry>,
    pub error_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionResponse {
    pub ok: bool,
    pub action: String,
    pub message: String,
    pub data: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct LoadedSessionPayload {
    pub meta: LibraryMeta,
    pub stream_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub detected_language: Option<String>,
    pub segments: Vec<Segment>,
    pub peaks: Vec<AudioPeak>,
    pub clips: Vec<ClipCandidate>,
    pub custom_clips: Vec<SavedCustomClip>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThumbnailReadyPayload {
    pub session_id: String,
    pub thumbnail_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StartTranscriptionResult {
    pub run_id: u64,
    pub cached_session: Option<LoadedSessionPayload>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FindMoreClipsResponse {
    pub added_clips: Vec<ClipCandidate>,
    pub all_clips: Vec<ClipCandidate>,
    pub exhausted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AttachCustomMediaResponse {
    pub title: String,
    pub duration: f64,
    pub stream_url: Option<String>,
    pub source_url: Option<String>,
    pub cached_session: Option<LoadedSessionPayload>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PipelineEventPayload {
    StageUpdate {
        run_id: u64,
        stage: String,
        progress: f32,
        message: String,
    },
    MediaInfo {
        run_id: u64,
        title: String,
        duration: f64,
        audio_path: String,
        stream_url: Option<String>,
        thumbnail_url: Option<String>,
    },
    AcousticPeaks {
        run_id: u64,
        peaks: Vec<AudioPeak>,
    },
    WhisperStatus {
        run_id: u64,
        progress: f32,
        message: String,
    },
    WhisperInfo {
        run_id: u64,
        detected_language: Option<String>,
        total_duration: f64,
    },
    WhisperSegment {
        run_id: u64,
        progress: f32,
        segment: Segment,
        count: usize,
        current_sec: f64,
        total_dur: f64,
        speed: f64,
    },
    TranscriptionDone {
        run_id: u64,
        detected_language: Option<String>,
        segments: Vec<Segment>,
    },
    ClipsReady {
        run_id: u64,
        clips: Vec<ClipCandidate>,
    },
    Success {
        run_id: u64,
        message: String,
        elapsed_secs: f64,
        from_library: bool,
        session_id: Option<String>,
        timing: ProcessingTiming,
    },
    Cancelled {
        run_id: u64,
    },
    Error {
        run_id: u64,
        error: String,
    },
}

fn emit_download_update(
    app: &AppHandle,
    id: &str,
    kind: &str,
    title: String,
    update: YtdlpProgressUpdate,
) {
    let _ = app.emit(
        "yttcliper://download",
        DownloadProgressPayload {
            id: id.to_string(),
            kind: kind.to_string(),
            title,
            status: update.status,
            progress: update.progress,
            downloaded_bytes: update.downloaded_bytes,
            total_bytes: update.total_bytes,
            speed: update.speed,
            eta: update.eta,
            message: update.message,
        },
    );
}

fn make_clip_download_cb(
    app: AppHandle,
    dl_id: String,
    title: String,
) -> Arc<dyn Fn(YtdlpProgressUpdate) + Send + Sync> {
    Arc::new(move |update| {
        emit_download_update(&app, &dl_id, "clip", title.clone(), update);
    })
}

fn get_library_root(state: &State<'_, AppState>) -> PathBuf {
    state
        .library_dir
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| resolve_data_dir().join("library"))
}

#[tauri::command]
fn report_frontend_error(source: String, message: String, stack: Option<String>) {
    let full_msg = format!("[Frontend: {}] {}", source, message);
    let details = stack.unwrap_or_default();
    append_crash_log("FRONTEND_ERROR", &full_msg, &details);
    AppLogger::crash(
        full_msg,
        if details.trim().is_empty() {
            None
        } else {
            Some(details)
        },
    );
}

#[tauri::command]
fn get_tools_setup_status() -> ToolsSetupProgressPayload {
    current_setup_status()
}

#[tauri::command]
fn get_media_stream_url(state: State<'_, AppState>) -> Option<String> {
    state.media_server.stream_url()
}

#[tauri::command]
async fn invoke_action(
    state: State<'_, AppState>,
    action: String,
    payload: Option<serde_json::Value>,
) -> Result<ActionResponse, String> {
    let act = action.trim().to_string();
    if act.is_empty() {
        return Err("Action name cannot be empty".to_string());
    }

    tauri::async_runtime::spawn_blocking(move || thread::sleep(Duration::from_millis(60)))
        .await
        .map_err(|e| format!("Task join error: {}", e))?;

    let is_processing = state.is_processing.load(Ordering::SeqCst);
    let seg_count = state.segments.lock().map(|s| s.len()).unwrap_or(0);
    let peak_count = state.peaks.lock().map(|p| p.len()).unwrap_or(0);

    Ok(ActionResponse {
        ok: true,
        action: act.clone(),
        message: format!("Action '{}' executed cleanly", act),
        data: serde_json::json!({
            "is_processing": is_processing,
            "segments": seg_count,
            "peaks": peak_count,
            "payload": payload.unwrap_or(serde_json::Value::Null),
        }),
    })
}

#[tauri::command]
async fn probe_environment() -> Result<EnvironmentProbe, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let gpu = probe_gpu_status();
        match gpu.vendor {
            GpuVendor::Nvidia | GpuVendor::Amd => {
                AppLogger::info_keyed(
                    "probe_gpu",
                    format!("Detected GPU: {}", gpu.display_label),
                );
            }
            GpuVendor::Cpu => {
                AppLogger::warn_keyed(
                    "probe_gpu",
                    "No dedicated GPU detected; CPU fallback will be used.",
                );
            }
        }

        let whisper = probe_whisper_status();
        let ready = whisper.worker_present && whisper.python_ready && whisper.ffmpeg_available;
        if ready {
            AppLogger::info_keyed(
                "probe_env",
                format!("Environment check passed: {}", whisper.summary),
            );
        } else {
            AppLogger::warn_keyed(
                "probe_env",
                format!("Environment check issue: {}", whisper.summary),
            );
        }

        EnvironmentProbe {
            gpu,
            whisper,
            ready,
        }
    })
    .await
    .map_err(|e| format!("Failed to probe environment: {}", e))
}

fn build_local_media_meta(path: PathBuf) -> Result<LocalMediaMeta, String> {
    if !path.exists() || !path.is_file() {
        return Err(format!("File not found: {}", path.display()));
    }
    if !Downloader::is_supported_media_file(&path) {
        return Err(
            "Unsupported file format. Choose MP3, WAV, M4A, FLAC, OGG, OPUS, MP4, MKV, MOV, or WEBM."
                .to_string(),
        );
    }

    let is_video = Downloader::is_video_file(&path);
    if is_setup_in_progress() && resolve_ffprobe().is_none() {
        let _ = wait_for_setup(None);
    }
    let duration = Downloader::probe_duration(&path).unwrap_or(0.0);
    let size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Media File")
        .to_string();

    AppLogger::info(format!(
        "Selected local file: {} (Duration: {:.1}s, Size: {})",
        path.display(),
        duration,
        format_file_size(size_bytes)
    ));

    Ok(LocalMediaMeta {
        path: path.to_string_lossy().to_string(),
        file_name,
        size_bytes,
        size_formatted: format_file_size(size_bytes),
        duration,
        is_video,
    })
}

#[tauri::command]
async fn inspect_local_file(path: String) -> Result<LocalMediaMeta, String> {
    tauri::async_runtime::spawn_blocking(move || build_local_media_meta(PathBuf::from(path.trim())))
        .await
        .map_err(|e| format!("Failed to inspect file: {}", e))?
}

#[tauri::command]
async fn pick_media_file(filter: Option<String>) -> Result<Option<LocalMediaMeta>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mode = filter.as_deref().map(str::trim).unwrap_or("");
        let mut dialog = rfd::FileDialog::new();
        dialog = match mode {
            "audio" => dialog
                .set_title("Select Audio File to Transcribe")
                .add_filter(
                    "Audio Files (*.mp3, *.m4a, *.wav...)",
                    &["mp3", "m4a", "wav", "flac", "ogg", "opus", "aac", "webm"],
                ),
            "video" => dialog
                .set_title("Select Video File to Transcribe")
                .add_filter(
                    "Video Files (*.mp4, *.mkv, *.mov...)",
                    &["mp4", "mkv", "mov", "webm", "avi"],
                ),
            _ => dialog
                .set_title("Select Video or Audio File to Transcribe")
                .add_filter(
                    "All Supported Media",
                    &[
                        "mp4", "mkv", "mov", "webm", "avi", "flv", "ts", "m4v", "wmv", "3gp", "mp3",
                        "wav", "m4a", "aac", "flac", "ogg", "opus",
                    ],
                )
                .add_filter(
                    "Video Files (*.mp4, *.mkv, *.mov...)",
                    &["mp4", "mkv", "mov", "webm", "avi", "flv", "ts", "m4v", "wmv"],
                )
                .add_filter(
                    "Audio Files (*.mp3, *.wav, *.m4a...)",
                    &["mp3", "wav", "m4a", "aac", "flac", "ogg", "opus"],
                ),
        };

        match dialog.pick_file() {
            Some(path) => Ok(Some(build_local_media_meta(path)?)),
            None => Ok(None),
        }
    })
    .await
    .map_err(|e| format!("Failed to open file dialog: {}", e))?
}

#[tauri::command]
async fn pick_and_read_txt_file() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let picked = rfd::FileDialog::new()
            .set_title("Import Timestamps (.txt)")
            .add_filter("Text File (*.txt)", &["txt"])
            .pick_file();

        match picked {
            Some(path) => {
                let text = std::fs::read_to_string(&path)
                    .map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
                Ok(Some(text))
            }
            None => Ok(None),
        }
    })
    .await
    .map_err(|e| format!("Failed to open .txt file dialog: {}", e))?
}

fn populate_state_from_library(
    state: &State<'_, AppState>,
    meta: &LibraryMeta,
    transcript: &models::LibraryTranscriptData,
    audio_opt: Option<PathBuf>,
) -> Option<String> {
    if let Ok(mut sid) = state.current_session_id.lock() {
        *sid = Some(meta.id.clone());
    }
    if let Ok(mut cid) = state.channel_id.lock() {
        *cid = meta.channel_id.clone().or_else(|| Some(meta.id.clone()));
    }
    if let Ok(mut t) = state.video_title.lock() {
        *t = meta.title.clone();
    }
    if let Ok(mut d) = state.total_duration.lock() {
        *d = transcript.total_duration.max(meta.total_duration);
    }
    if let Ok(mut l) = state.detected_language.lock() {
        *l = transcript.detected_language.clone();
    }
    if let Ok(mut sl) = state.selected_language.lock() {
        *sl = meta
            .selected_language
            .clone()
            .or_else(|| transcript.detected_language.clone());
    }
    if let Ok(mut segs) = state.segments.lock() {
        *segs = transcript.segments.clone();
    }
    if let Ok(mut pks) = state.peaks.lock() {
        *pks = transcript.peaks.clone();
    }
    if let Ok(mut cls) = state.clips.lock() {
        *cls = transcript.clips.clone();
    }
    if let Ok(mut su) = state.source_url.lock() {
        *su = meta.source_url.clone();
    }
    if let Ok(mut vp) = state.video_path.lock() {
        *vp = meta
            .local_file_path
            .as_ref()
            .map(PathBuf::from)
            .filter(|p| p.exists() && Downloader::is_video_file(p));
    }
    if let Ok(mut ap) = state.audio_path.lock() {
        *ap = audio_opt.clone();
    }
    state.media_server.set_active_file(audio_opt);
    state.media_server.stream_url()
}

#[tauri::command]
async fn start_transcription(
    app: AppHandle,
    state: State<'_, AppState>,
    url_or_path: String,
    model: String,
    language: Option<String>,
    run_id: Option<u64>,
) -> Result<StartTranscriptionResult, String> {
    let trimmed = url_or_path.trim().to_string();
    if trimmed.is_empty() {
        return Err("Please enter a link or select a video/audio file first.".to_string());
    }

    if let Ok(mut guard) = state.cancel_token.lock() {
        if let Some(prev) = guard.take() {
            prev.cancel();
        }
    }

    let run_id = match run_id {
        Some(client_id) if client_id > state.current_run_id.load(Ordering::SeqCst) => {
            state.current_run_id.store(client_id, Ordering::SeqCst);
            client_id
        }
        _ => state.current_run_id.fetch_add(1, Ordering::SeqCst) + 1,
    };
    let library_root = get_library_root(&state);

    // Run source hashing / duplicate library lookup off the main command thread to avoid UI freezes on large files.
    let lib_root_clone = library_root.clone();
    let trimmed_clone = trimmed.clone();
    let existing = tauri::async_runtime::spawn_blocking(move || {
        find_existing_session(&lib_root_clone, &trimmed_clone)
    })
    .await
    .map_err(|e| format!("Library lookup task failed: {}", e))?;

    if state.current_run_id.load(Ordering::SeqCst) != run_id {
        return Err("Superseded by a newer transcription request.".to_string());
    }

    // Duplicate Link / Local File Detection: return directly so frontend updates atomically without race-prone events
    if let Some((mut meta, transcript, audio_opt, custom_clips)) = existing {
        state.is_processing.store(false, Ordering::SeqCst);
        let stream_url = populate_state_from_library(&state, &meta, &transcript, audio_opt);
        let thumbnail_url = state.media_server.thumbnail_url(&meta.id);
        meta.thumbnail_url = thumbnail_url.clone();
        AppLogger::info(format!(
            "Duplicate source detected ({}): loaded '{}' instantly from local library.",
            meta.id, meta.title
        ));

        return Ok(StartTranscriptionResult {
            run_id,
            cached_session: Some(LoadedSessionPayload {
                meta,
                stream_url,
                thumbnail_url,
                detected_language: transcript.detected_language,
                segments: transcript.segments,
                peaks: transcript.peaks,
                clips: transcript.clips,
                custom_clips,
            }),
        });
    }

    let token = Arc::new(CancellationToken::new());
    if let Ok(mut guard) = state.cancel_token.lock() {
        *guard = Some(Arc::clone(&token));
    }

    state.is_processing.store(true, Ordering::SeqCst);
    state.media_server.set_active_file(None);
    if let Ok(mut sid) = state.current_session_id.lock() {
        *sid = None;
    }
    if let Ok(mut cid) = state.channel_id.lock() {
        *cid = None;
    }
    if let Ok(mut s) = state.segments.lock() {
        s.clear();
    }
    if let Ok(mut p) = state.peaks.lock() {
        p.clear();
    }
    if let Ok(mut c) = state.clips.lock() {
        c.clear();
    }
    if let Ok(mut ap) = state.audio_path.lock() {
        *ap = None;
    }
    if let Ok(mut vp) = state.video_path.lock() {
        *vp = None;
    }
    if let Ok(mut su) = state.source_url.lock() {
        *su = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            Some(trimmed.clone())
        } else {
            None
        };
    }
    if let Ok(mut lang) = state.detected_language.lock() {
        *lang = None;
    }
    if let Ok(mut sl) = state.selected_language.lock() {
        *sl = None;
    }

    let whisper_choice = WhisperModelChoice::from_model_name(&model);
    let language_mode = normalize_language_mode(language.as_deref());
    if let Ok(mut sl) = state.selected_language.lock() {
        *sl = Some(language_mode.clone());
    }
    AppLogger::info(format!(
        "Starting transcription run #{} (model: {}, language: {}) for: {}",
        run_id,
        whisper_choice.model_name(),
        language_mode,
        trimmed
    ));

    thread::spawn(move || {
        if is_setup_in_progress() {
            let _ = app.emit(
                "yttcliper://pipeline",
                PipelineEventPayload::StageUpdate {
                    run_id,
                    stage: "downloading".to_string(),
                    progress: 1.0,
                    message: "Finishing initial tool setup...".to_string(),
                },
            );
            if wait_for_setup(Some(&token)).is_err() || token.is_cancelled() {
                finish_cancelled(&app, run_id, &token);
                return;
            }
        }

        let _ = app.emit(
            "yttcliper://pipeline",
            PipelineEventPayload::StageUpdate {
                run_id,
                stage: "downloading".to_string(),
                progress: 2.0,
                message: "Initializing media source...".to_string(),
            },
        );
        let total_start = Instant::now();
        let session_cache_dir = resolve_session_cache_dir();
        let downloader = Downloader::new();
        let audio_dsp = AudioDspAnalyzer::new();
        let whisper_runner = WhisperWorkerRunner::new();

        // Stage 1: MP3-first extraction/download
        let dl_start = Instant::now();
        let app_dl = app.clone();
        let app_dl_bar = app.clone();
        let dl_id = format!("media-{}", run_id);
        let media = match downloader.fetch_audio(
            &trimmed,
            &session_cache_dir,
            &token,
            move |pct, msg| {
                let _ = app_dl.emit(
                    "yttcliper://pipeline",
                    PipelineEventPayload::StageUpdate {
                        run_id,
                        stage: "downloading".to_string(),
                        progress: pct,
                        message: msg,
                    },
                );
            },
            move |title, update| {
                emit_download_update(&app_dl_bar, &dl_id, "media", title, update);
            },
        ) {
            Ok(m) => m,
            Err(_) if token.is_cancelled() => {
                finish_cancelled(&app, run_id, &token);
                return;
            }
            Err(e) => {
                AppLogger::error(format!("Media ingestion failed: {}", e), None);
                finish_error(&app, run_id, e);
                return;
            }
        };
        let download_secs = dl_start.elapsed().as_secs_f64();

        if token.is_cancelled() {
            finish_cancelled(&app, run_id, &token);
            return;
        }

        AppLogger::info(format!(
            "Stage [Native Audio Fetch] finished in {} — {} ({:.1}s media)",
            format_duration_mmss_tenths(download_secs),
            media.title,
            media.duration
        ));

        let app_state = app.state::<AppState>();
        if app_state.current_run_id.load(Ordering::SeqCst) != run_id {
            return;
        }
        if let Ok(mut t) = app_state.video_title.lock() {
            *t = media.title.clone();
        }
        let resolved_source_id = resolve_source_identity(&trimmed).ok().map(|ident| match ident {
            SourceIdentity::YouTube { id, .. }
            | SourceIdentity::GenericUrl { id, .. }
            | SourceIdentity::LocalFile { id, .. } => id,
        });
        let voiceprint_channel_id = media
            .channel_id
            .clone()
            .or(resolved_source_id);
        if let Ok(mut cid) = app_state.channel_id.lock() {
            *cid = voiceprint_channel_id.clone();
        }
        if let Ok(mut d) = app_state.total_duration.lock() {
            *d = media.duration;
        }
        if let Ok(mut ap) = app_state.audio_path.lock() {
            *ap = Some(media.audio_path.clone());
        }
        if let Ok(mut vp) = app_state.video_path.lock() {
            *vp = media.video_path.clone();
        }
        app_state
            .media_server
            .set_active_file(Some(media.audio_path.clone()));
        let stream_url = app_state.media_server.stream_url();

        let _ = app.emit(
            "yttcliper://pipeline",
            PipelineEventPayload::MediaInfo {
                run_id,
                title: media.title.clone(),
                duration: media.duration,
                audio_path: media.audio_path.to_string_lossy().to_string(),
                stream_url,
                thumbnail_url: None,
            },
        );

        // Stage 2: GPU Peak Detection
        let peak_start = Instant::now();
        let app_dsp = app.clone();
        let peaks = match audio_dsp.detect_excitement_peaks(
            &media.audio_path,
            &token,
            move |pct, msg| {
                let _ = app_dsp.emit(
                    "yttcliper://pipeline",
                    PipelineEventPayload::StageUpdate {
                        run_id,
                        stage: "analyzing_audio".to_string(),
                        progress: pct,
                        message: msg,
                    },
                );
            },
        ) {
            Ok(p) => p,
            Err(_) if token.is_cancelled() => {
                finish_cancelled(&app, run_id, &token);
                return;
            }
            Err(e) => {
                let err = format!("Audio peak analysis error: {}", e);
                AppLogger::error(&err, None);
                finish_error(&app, run_id, err);
                return;
            }
        };
        let peak_detection_secs = peak_start.elapsed().as_secs_f64();

        if token.is_cancelled() || app_state.current_run_id.load(Ordering::SeqCst) != run_id {
            if token.is_cancelled() {
                finish_cancelled(&app, run_id, &token);
            }
            return;
        }

        AppLogger::info(format!(
            "Stage [Peak Detection] finished in {} — {} hype peaks detected.",
            format_duration_mmss_tenths(peak_detection_secs),
            peaks.len()
        ));
        if let Ok(mut p) = app_state.peaks.lock() {
            *p = peaks.clone();
        }
        let _ = app.emit(
            "yttcliper://pipeline",
            PipelineEventPayload::AcousticPeaks {
                run_id,
                peaks: peaks.clone(),
            },
        );

        // Stage 3: GPU Transcription
        let tr_start = Instant::now();
        let app_w = app.clone();
        let mut transcript_result = match whisper_runner.transcribe(
            &media.audio_path,
            &whisper_choice,
            &language_mode,
            &session_cache_dir,
            &token,
            move |evt| match evt {
                WorkerStreamEvent::Status { progress, message } => {
                    let _ = app_w.emit(
                        "yttcliper://pipeline",
                        PipelineEventPayload::WhisperStatus {
                            run_id,
                            progress,
                            message,
                        },
                    );
                }
                WorkerStreamEvent::Info {
                    detected_language,
                    total_duration,
                } => {
                    let st = app_w.state::<AppState>();
                    if st.current_run_id.load(Ordering::SeqCst) != run_id {
                        return;
                    }
                    if let Ok(mut l) = st.detected_language.lock() {
                        *l = detected_language.clone();
                    }
                    if total_duration > 0.0 {
                        if let Ok(mut d) = st.total_duration.lock() {
                            *d = total_duration;
                        }
                    }
                    let _ = app_w.emit(
                        "yttcliper://pipeline",
                        PipelineEventPayload::WhisperInfo {
                            run_id,
                            detected_language,
                            total_duration,
                        },
                    );
                }
                WorkerStreamEvent::Segment {
                    segment,
                    progress,
                    count,
                    current_sec,
                    total_dur,
                    speed,
                } => {
                    let st = app_w.state::<AppState>();
                    if st.current_run_id.load(Ordering::SeqCst) != run_id {
                        return;
                    }
                    if let Ok(mut segs) = st.segments.lock() {
                        if !segs.iter().any(|s| s.id == segment.id) {
                            segs.push(segment.clone());
                        }
                    }
                    let _ = app_w.emit(
                        "yttcliper://pipeline",
                        PipelineEventPayload::WhisperSegment {
                            run_id,
                            progress,
                            segment,
                            count,
                            current_sec,
                            total_dur,
                            speed,
                        },
                    );
                }
            },
        ) {
            Ok(tr) => tr,
            Err(_) if token.is_cancelled() => {
                finish_cancelled(&app, run_id, &token);
                return;
            }
            Err(e) => {
                let err = format!("Transcription error: {}", e);
                AppLogger::error(&err, None);
                finish_error(&app, run_id, err);
                return;
            }
        };
        let transcription_secs = tr_start.elapsed().as_secs_f64();

        if app_state.current_run_id.load(Ordering::SeqCst) != run_id || token.is_cancelled() {
            if token.is_cancelled() {
                finish_cancelled(&app, run_id, &token);
            }
            return;
        }

        // Stage 4: Lightweight ONNX Speaker Voiceprint Brain (runs sequentially after Whisper unloads, <= 0.4 GB VRAM)
        let stem = media
            .audio_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("audio");
        let transcript_json_path = session_cache_dir.join(format!("{}_transcript.json", stem));
        let voiceprints_dir = resolve_voiceprints_dir(&library_root);
        let _ = app.emit(
            "yttcliper://pipeline",
            PipelineEventPayload::WhisperStatus {
                run_id,
                progress: 96.0,
                message: "Identifying streamer voiceprint vs. game audio...".to_string(),
            },
        );
        let app_sb = app.clone();
        let speaker_brain = SpeakerBrainRunner::new();
        match speaker_brain.analyze(
            &media.audio_path,
            &transcript_json_path,
            voiceprint_channel_id.as_deref(),
            Some(&media.channel),
            &voiceprints_dir,
            None,
            Some(&token),
            move |msg| {
                let _ = app_sb.emit(
                    "yttcliper://pipeline",
                    PipelineEventPayload::WhisperStatus {
                        run_id,
                        progress: 98.0,
                        message: msg,
                    },
                );
            },
        ) {
            Ok(outcome) => {
                if !outcome.segments.is_empty() {
                    transcript_result.segments = outcome.segments;
                }
                AppLogger::info(format!(
                    "Stage [Speaker Voiceprint Brain] tagged {}/{} streamer segments (provider: {}, onnx: {}).",
                    outcome.streamer_segments,
                    outcome.total_segments,
                    outcome.provider,
                    outcome.used_onnx
                ));
            }
            Err(_) if token.is_cancelled() => {
                finish_cancelled(&app, run_id, &token);
                return;
            }
            Err(e) => {
                AppLogger::warn(format!("Speaker voiceprint brain skipped: {}", e));
            }
        }

        if app_state.current_run_id.load(Ordering::SeqCst) != run_id {
            return;
        }
        if let Ok(mut l) = app_state.detected_language.lock() {
            *l = transcript_result.detected_language.clone();
        }
        if let Ok(mut segs) = app_state.segments.lock() {
            *segs = transcript_result.segments.clone();
        }

        let total_dur = transcript_result.total_duration.max(media.duration);
        if let Ok(mut d) = app_state.total_duration.lock() {
            *d = total_dur;
        }
        let generated_clips =
            generate_clip_candidates(&transcript_result.segments, &peaks, total_dur);
        if let Ok(mut c) = app_state.clips.lock() {
            *c = generated_clips.clone();
        }

        let total_secs = total_start.elapsed().as_secs_f64();
        let timing = ProcessingTiming {
            download_secs,
            peak_detection_secs,
            transcription_secs,
            total_secs,
        };

        AppLogger::info(format!(
            "Stage [GPU Transcription] finished in {} ({} segments, lang: {:?}). Total Processing Time: {}. GPU VRAM released.",
            format_duration_mmss_tenths(transcription_secs),
            transcript_result.segments.len(),
            transcript_result.detected_language,
            format_duration_mmss_tenths(total_secs)
        ));

        if app_state.current_run_id.load(Ordering::SeqCst) != run_id || token.is_cancelled() {
            return;
        }

        // Persist organized session in portable library/<normalized_id>/ (or AppData fallback)
        let saved_session_id = match save_session(
            &library_root,
            &trimmed,
            &media.title,
            &media.audio_path,
            media.channel_id.clone(),
            transcript_result.detected_language.clone(),
            Some(language_mode.clone()),
            total_dur,
            &transcript_result.segments,
            &peaks,
            &generated_clips,
            timing.clone(),
        ) {
            Ok((saved_meta, persistent_mp3)) => {
                if app_state.current_run_id.load(Ordering::SeqCst) != run_id {
                    return;
                }
                let sid_str = saved_meta.id.clone();
                let video_id_for_thumb = saved_meta.video_id.clone();
                if let Ok(mut sid) = app_state.current_session_id.lock() {
                    *sid = Some(saved_meta.id);
                }
                if let Ok(mut ap) = app_state.audio_path.lock() {
                    *ap = Some(persistent_mp3.clone());
                }
                app_state
                    .media_server
                    .set_active_file(Some(persistent_mp3.clone()));
                Downloader::clean_session_cache(&session_cache_dir);

                let thumb_url_now = app_state.media_server.thumbnail_url(&sid_str);
                let _ = app.emit(
                    "yttcliper://pipeline",
                    PipelineEventPayload::MediaInfo {
                        run_id,
                        title: media.title.clone(),
                        duration: total_dur,
                        audio_path: persistent_mp3.to_string_lossy().to_string(),
                        stream_url: app_state.media_server.stream_url(),
                        thumbnail_url: thumb_url_now.clone(),
                    },
                );

                // Background non-blocking YouTube thumbnail download + disk cache
                let settings_now = read_settings_from_disk(&library_root);
                if settings_now.load_thumbnails
                    && thumb_url_now.is_none()
                    && (video_id_for_thumb.is_some() || media.thumbnail_url.is_some())
                {
                    spawn_background_thumbnail_fetch(
                        app.clone(),
                        library_root.clone(),
                        sid_str.clone(),
                        video_id_for_thumb,
                        media.thumbnail_url.clone(),
                    );
                }
                Some(sid_str)
            }
            Err(e) => {
                AppLogger::warn(format!("Failed to persist session to library: {}", e));
                None
            }
        };

        app_state.is_processing.store(false, Ordering::SeqCst);

        let _ = app.emit(
            "yttcliper://pipeline",
            PipelineEventPayload::TranscriptionDone {
                run_id,
                detected_language: transcript_result.detected_language,
                segments: transcript_result.segments,
            },
        );
        let _ = app.emit(
            "yttcliper://pipeline",
            PipelineEventPayload::ClipsReady {
                run_id,
                clips: generated_clips,
            },
        );
        let _ = app.emit(
            "yttcliper://pipeline",
            PipelineEventPayload::Success {
                run_id,
                message: format!(
                    "Transcription complete in {}!",
                    format_seconds(total_secs)
                ),
                elapsed_secs: total_secs,
                from_library: false,
                session_id: saved_session_id,
                timing,
            },
        );
    });

    Ok(StartTranscriptionResult {
        run_id,
        cached_session: None,
    })
}

fn finish_cancelled(app: &AppHandle, run_id: u64, token: &CancellationToken) {
    let state = app.state::<AppState>();
    if state.current_run_id.load(Ordering::SeqCst) == run_id {
        state.is_processing.store(false, Ordering::SeqCst);
        if token.try_claim_cancel_emit() {
            let _ = app.emit(
                "yttcliper://pipeline",
                PipelineEventPayload::Cancelled { run_id },
            );
        }
    }
}

fn finish_error(app: &AppHandle, run_id: u64, error: String) {
    let state = app.state::<AppState>();
    if state.current_run_id.load(Ordering::SeqCst) == run_id {
        state.is_processing.store(false, Ordering::SeqCst);
        let _ = app.emit(
            "yttcliper://pipeline",
            PipelineEventPayload::Error { run_id, error },
        );
    }
}

#[tauri::command]
fn stop_transcription(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if !state.is_processing.load(Ordering::SeqCst) {
        return Ok(());
    }
    AppLogger::warn("Stop requested by user. Terminating active worker...");
    let mut should_emit = true;
    if let Ok(guard) = state.cancel_token.lock() {
        if let Some(token) = guard.as_ref() {
            token.cancel();
            should_emit = token.try_claim_cancel_emit();
        }
    }
    state.is_processing.store(false, Ordering::SeqCst);
    if should_emit {
        let run_id = state.current_run_id.load(Ordering::SeqCst);
        let _ = app.emit(
            "yttcliper://pipeline",
            PipelineEventPayload::Cancelled { run_id },
        );
    }
    Ok(())
}

#[tauri::command]
async fn find_more_clips(state: State<'_, AppState>) -> Result<FindMoreClipsResponse, String> {
    if state.is_processing.load(Ordering::SeqCst) {
        return Err("Wait for transcription to finish before finding more clips.".to_string());
    }

    let segments = state
        .segments
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    if segments.is_empty() {
        return Err("No transcript loaded to analyze for more clips.".to_string());
    }
    let peaks = state.peaks.lock().map(|p| p.clone()).unwrap_or_default();
    let total_duration = state.total_duration.lock().map(|d| *d).unwrap_or(0.0);
    let existing_clips = state.clips.lock().map(|c| c.clone()).unwrap_or_default();
    let session_id = state.current_session_id.lock().ok().and_then(|g| g.clone());
    let library_root = get_library_root(&state);

    let (added, updated_all) = tauri::async_runtime::spawn_blocking(move || {
        let added = find_more_clip_candidates(&segments, &peaks, total_duration, &existing_clips);
        let mut all = existing_clips;
        for clip in &added {
            if !all.iter().any(|e| e.id == clip.id) {
                all.push(clip.clone());
            }
        }
        all.sort_by(|a, b| {
            a.start_sec
                .partial_cmp(&b.start_sec)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    a.end_sec
                        .partial_cmp(&b.end_sec)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });
        (added, all)
    })
    .await
    .map_err(|e| format!("Failed to analyze script for more clips: {}", e))?;

    if !added.is_empty() {
        if let Ok(mut c) = state.clips.lock() {
            *c = updated_all.clone();
        }
        if let Some(sid) = session_id {
            if let Err(e) = update_session_clips(&library_root, &sid, &updated_all) {
                AppLogger::warn(format!("Could not persist additional clips to library: {}", e));
            }
        }
        AppLogger::info(format!(
            "Script analyzer discovered {} additional clip(s) (total: {}).",
            added.len(),
            updated_all.len()
        ));
    }

    Ok(FindMoreClipsResponse {
        exhausted: added.is_empty(),
        added_clips: added,
        all_clips: updated_all,
    })
}

#[tauri::command]
fn delete_auto_clips(
    state: State<'_, AppState>,
    clip_ids: Vec<String>,
) -> Result<Vec<ClipCandidate>, String> {
    if state.is_processing.load(Ordering::SeqCst) {
        return Err("Wait for transcription to finish before deleting clips.".to_string());
    }
    let remove_set: std::collections::HashSet<String> = clip_ids.into_iter().collect();
    if remove_set.is_empty() {
        return Ok(state.clips.lock().map(|c| c.clone()).unwrap_or_default());
    }

    let (removed_count, remaining) = {
        let mut guard = state
            .clips
            .lock()
            .map_err(|_| "Failed to lock clips state".to_string())?;
        let before = guard.len();
        guard.retain(|c| !remove_set.contains(&c.id));
        (before.saturating_sub(guard.len()), guard.clone())
    };

    if removed_count > 0 {
        let session_id = state.current_session_id.lock().ok().and_then(|g| g.clone());
        let library_root = get_library_root(&state);
        if let Some(sid) = session_id {
            if let Err(e) = update_session_clips(&library_root, &sid, &remaining) {
                AppLogger::warn(format!("Could not persist clip deletion to library: {}", e));
            }
        }
        AppLogger::info(format!(
            "Deleted {} clip(s) ({} remaining).",
            removed_count,
            remaining.len()
        ));
    }

    Ok(remaining)
}

#[tauri::command]
async fn reprocess_clips_audio(
    app: AppHandle,
    state: State<'_, AppState>,
    model: String,
    language: Option<String>,
    run_id: Option<u64>,
) -> Result<u64, String> {
    if state.is_processing.load(Ordering::SeqCst) {
        return Err("Wait for the active transcription job to finish before reprocessing.".to_string());
    }

    let audio_path = state
        .audio_path
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .filter(|p| p.exists() && p.is_file())
        .ok_or_else(|| {
            "No cached audio file is loaded in this session. Load a session with audio or transcribe a source first.".to_string()
        })?;

    if let Ok(mut guard) = state.cancel_token.lock() {
        if let Some(prev) = guard.take() {
            prev.cancel();
        }
    }

    let run_id = match run_id {
        Some(client_id) if client_id > state.current_run_id.load(Ordering::SeqCst) => {
            state.current_run_id.store(client_id, Ordering::SeqCst);
            client_id
        }
        _ => state.current_run_id.fetch_add(1, Ordering::SeqCst) + 1,
    };

    let library_root = get_library_root(&state);
    let session_id = state.current_session_id.lock().ok().and_then(|g| g.clone());
    let existing_peaks = state.peaks.lock().map(|p| p.clone()).unwrap_or_default();
    let media_title = state
        .video_title
        .lock()
        .map(|t| t.clone())
        .unwrap_or_else(|_| "Audio Session".to_string());
    let known_duration = state.total_duration.lock().map(|d| *d).unwrap_or(0.0);
    let source_url = state.source_url.lock().ok().and_then(|g| g.clone());
    let voiceprint_channel_id = state
        .channel_id
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .or_else(|| session_id.clone());

    let token = Arc::new(CancellationToken::new());
    if let Ok(mut guard) = state.cancel_token.lock() {
        *guard = Some(Arc::clone(&token));
    }

    state.is_processing.store(true, Ordering::SeqCst);
    if let Ok(mut s) = state.segments.lock() {
        s.clear();
    }
    if let Ok(mut c) = state.clips.lock() {
        c.clear();
    }
    if let Ok(mut lang) = state.detected_language.lock() {
        *lang = None;
    }
    if let Ok(mut sl) = state.selected_language.lock() {
        *sl = None;
    }

    let whisper_choice = WhisperModelChoice::from_model_name(&model);
    let language_mode = normalize_language_mode(language.as_deref());
    if let Ok(mut sl) = state.selected_language.lock() {
        *sl = Some(language_mode.clone());
    }

    AppLogger::info(format!(
        "Reprocessing loaded audio run #{} (model: {}, language: {}) for: {}",
        run_id,
        whisper_choice.model_name(),
        language_mode,
        media_title
    ));

    thread::spawn(move || {
        if is_setup_in_progress() {
            let _ = app.emit(
                "yttcliper://pipeline",
                PipelineEventPayload::StageUpdate {
                    run_id,
                    stage: "analyzing_audio".to_string(),
                    progress: 1.0,
                    message: "Finishing initial tool setup...".to_string(),
                },
            );
            if wait_for_setup(Some(&token)).is_err() || token.is_cancelled() {
                finish_cancelled(&app, run_id, &token);
                return;
            }
        }

        let total_start = Instant::now();
        let session_cache_dir = resolve_session_cache_dir();
        let _ = std::fs::create_dir_all(&session_cache_dir);
        let audio_dsp = AudioDspAnalyzer::new();
        let whisper_runner = WhisperWorkerRunner::new();

        let app_state = app.state::<AppState>();

        // Reuse existing peaks if present, otherwise detect peaks
        let peak_start = Instant::now();
        let peaks = if !existing_peaks.is_empty() {
            existing_peaks
        } else {
            let app_dsp = app.clone();
            match audio_dsp.detect_excitement_peaks(&audio_path, &token, move |pct, msg| {
                let _ = app_dsp.emit(
                    "yttcliper://pipeline",
                    PipelineEventPayload::StageUpdate {
                        run_id,
                        stage: "analyzing_audio".to_string(),
                        progress: pct,
                        message: msg,
                    },
                );
            }) {
                Ok(p) => p,
                Err(_) if token.is_cancelled() => {
                    finish_cancelled(&app, run_id, &token);
                    return;
                }
                Err(e) => {
                    let err = format!("Audio peak analysis error: {}", e);
                    AppLogger::error(&err, None);
                    finish_error(&app, run_id, err);
                    return;
                }
            }
        };
        let peak_detection_secs = peak_start.elapsed().as_secs_f64();

        if token.is_cancelled() || app_state.current_run_id.load(Ordering::SeqCst) != run_id {
            if token.is_cancelled() {
                finish_cancelled(&app, run_id, &token);
            }
            return;
        }

        if let Ok(mut p) = app_state.peaks.lock() {
            *p = peaks.clone();
        }
        let _ = app.emit(
            "yttcliper://pipeline",
            PipelineEventPayload::AcousticPeaks {
                run_id,
                peaks: peaks.clone(),
            },
        );

        let tr_start = Instant::now();
        let app_w = app.clone();
        let mut transcript_result = match whisper_runner.transcribe(
            &audio_path,
            &whisper_choice,
            &language_mode,
            &session_cache_dir,
            &token,
            move |evt| match evt {
                WorkerStreamEvent::Status { progress, message } => {
                    let _ = app_w.emit(
                        "yttcliper://pipeline",
                        PipelineEventPayload::WhisperStatus {
                            run_id,
                            progress,
                            message,
                        },
                    );
                }
                WorkerStreamEvent::Info {
                    detected_language,
                    total_duration,
                } => {
                    let st = app_w.state::<AppState>();
                    if st.current_run_id.load(Ordering::SeqCst) != run_id {
                        return;
                    }
                    if let Ok(mut l) = st.detected_language.lock() {
                        *l = detected_language.clone();
                    }
                    if total_duration > 0.0 {
                        if let Ok(mut d) = st.total_duration.lock() {
                            *d = total_duration;
                        }
                    }
                    let _ = app_w.emit(
                        "yttcliper://pipeline",
                        PipelineEventPayload::WhisperInfo {
                            run_id,
                            detected_language,
                            total_duration,
                        },
                    );
                }
                WorkerStreamEvent::Segment {
                    segment,
                    progress,
                    count,
                    current_sec,
                    total_dur,
                    speed,
                } => {
                    let st = app_w.state::<AppState>();
                    if st.current_run_id.load(Ordering::SeqCst) != run_id {
                        return;
                    }
                    if let Ok(mut segs) = st.segments.lock() {
                        if !segs.iter().any(|s| s.id == segment.id) {
                            segs.push(segment.clone());
                        }
                    }
                    let _ = app_w.emit(
                        "yttcliper://pipeline",
                        PipelineEventPayload::WhisperSegment {
                            run_id,
                            progress,
                            segment,
                            count,
                            current_sec,
                            total_dur,
                            speed,
                        },
                    );
                }
            },
        ) {
            Ok(tr) => tr,
            Err(_) if token.is_cancelled() => {
                finish_cancelled(&app, run_id, &token);
                return;
            }
            Err(e) => {
                let err = format!("Reprocess transcription error: {}", e);
                AppLogger::error(&err, None);
                finish_error(&app, run_id, err);
                return;
            }
        };
        let transcription_secs = tr_start.elapsed().as_secs_f64();

        if app_state.current_run_id.load(Ordering::SeqCst) != run_id || token.is_cancelled() {
            if token.is_cancelled() {
                finish_cancelled(&app, run_id, &token);
            }
            return;
        }

        let stem = audio_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("audio");
        let transcript_json_path = session_cache_dir.join(format!("{}_transcript.json", stem));
        let voiceprints_dir = resolve_voiceprints_dir(&library_root);
        let app_sb = app.clone();
        let speaker_brain = SpeakerBrainRunner::new();
        match speaker_brain.analyze(
            &audio_path,
            &transcript_json_path,
            voiceprint_channel_id.as_deref(),
            Some(&media_title),
            &voiceprints_dir,
            None,
            Some(&token),
            move |msg| {
                let _ = app_sb.emit(
                    "yttcliper://pipeline",
                    PipelineEventPayload::WhisperStatus {
                        run_id,
                        progress: 98.0,
                        message: msg,
                    },
                );
            },
        ) {
            Ok(outcome) => {
                if !outcome.segments.is_empty() {
                    transcript_result.segments = outcome.segments;
                }
                AppLogger::info(format!(
                    "Speaker Voiceprint Brain tagged {}/{} streamer segments (provider: {}).",
                    outcome.streamer_segments, outcome.total_segments, outcome.provider
                ));
            }
            Err(_) if token.is_cancelled() => {
                finish_cancelled(&app, run_id, &token);
                return;
            }
            Err(e) => {
                AppLogger::warn(format!("Speaker voiceprint brain skipped during reprocess: {}", e));
            }
        }

        if app_state.current_run_id.load(Ordering::SeqCst) != run_id {
            return;
        }
        if let Ok(mut l) = app_state.detected_language.lock() {
            *l = transcript_result.detected_language.clone();
        }
        if let Ok(mut segs) = app_state.segments.lock() {
            *segs = transcript_result.segments.clone();
        }

        let total_dur = transcript_result.total_duration.max(known_duration);
        if let Ok(mut d) = app_state.total_duration.lock() {
            *d = total_dur;
        }
        let generated_clips =
            generate_clip_candidates(&transcript_result.segments, &peaks, total_dur);
        if let Ok(mut c) = app_state.clips.lock() {
            *c = generated_clips.clone();
        }

        let total_secs = total_start.elapsed().as_secs_f64();
        let timing = ProcessingTiming {
            download_secs: 0.0,
            peak_detection_secs,
            transcription_secs,
            total_secs,
        };

        AppLogger::info(format!(
            "Reprocessed audio in {} ({} segments, {} clips, lang: {:?}). GPU VRAM released.",
            format_duration_mmss_tenths(total_secs),
            transcript_result.segments.len(),
            generated_clips.len(),
            transcript_result.detected_language
        ));

        if app_state.current_run_id.load(Ordering::SeqCst) != run_id || token.is_cancelled() {
            return;
        }

        let saved_session_id = if let Some(sid) = session_id {
            if let Err(e) = update_session_reprocessed(
                &library_root,
                &sid,
                transcript_result.detected_language.clone(),
                Some(language_mode.clone()),
                total_dur,
                &transcript_result.segments,
                &peaks,
                &generated_clips,
                timing.clone(),
            ) {
                AppLogger::warn(format!("Could not update reprocessed session in library: {}", e));
            }
            Some(sid)
        } else {
            let source_key = source_url
                .as_deref()
                .unwrap_or_else(|| audio_path.to_str().unwrap_or("local_audio"));
            if let Ok((saved_meta, _)) = save_session(
                &library_root,
                source_key,
                &media_title,
                &audio_path,
                voiceprint_channel_id.clone(),
                transcript_result.detected_language.clone(),
                Some(language_mode.clone()),
                total_dur,
                &transcript_result.segments,
                &peaks,
                &generated_clips,
                timing.clone(),
            ) {
                let sid_str = saved_meta.id.clone();
                if let Ok(mut sid) = app_state.current_session_id.lock() {
                    *sid = Some(saved_meta.id);
                }
                Some(sid_str)
            } else {
                None
            }
        };

        app_state.is_processing.store(false, Ordering::SeqCst);

        let _ = app.emit(
            "yttcliper://pipeline",
            PipelineEventPayload::TranscriptionDone {
                run_id,
                detected_language: transcript_result.detected_language,
                segments: transcript_result.segments,
            },
        );
        let _ = app.emit(
            "yttcliper://pipeline",
            PipelineEventPayload::ClipsReady {
                run_id,
                clips: generated_clips,
            },
        );
        let _ = app.emit(
            "yttcliper://pipeline",
            PipelineEventPayload::Success {
                run_id,
                message: format!(
                    "Audio reprocessed in {}!",
                    format_seconds(total_secs)
                ),
                elapsed_secs: total_secs,
                from_library: false,
                session_id: saved_session_id,
                timing,
            },
        );
    });

    Ok(run_id)
}

#[tauri::command]
async fn attach_custom_media_source(
    state: State<'_, AppState>,
    url_or_path: String,
) -> Result<AttachCustomMediaResponse, String> {
    if state.is_processing.load(Ordering::SeqCst) {
        return Err("Wait for transcription to finish before switching media source.".to_string());
    }
    let trimmed = url_or_path.trim().to_string();
    if trimmed.is_empty() {
        return Err("Please enter a link or select a local audio/video file.".to_string());
    }

    let library_root = get_library_root(&state);
    let lib_root_clone = library_root.clone();
    let trimmed_clone = trimmed.clone();
    let existing = tauri::async_runtime::spawn_blocking(move || {
        find_existing_session(&lib_root_clone, &trimmed_clone)
    })
    .await
    .map_err(|e| format!("Library lookup failed: {}", e))?;

    if let Some((mut meta, transcript, audio_opt, custom_clips)) = existing {
        let stream_url = populate_state_from_library(&state, &meta, &transcript, audio_opt);
        let thumbnail_url = state.media_server.thumbnail_url(&meta.id);
        meta.thumbnail_url = thumbnail_url.clone();
        let title = meta.title.clone();
        let duration = transcript.total_duration.max(meta.total_duration);
        let source_url = meta.source_url.clone();
        return Ok(AttachCustomMediaResponse {
            title,
            duration,
            stream_url,
            source_url,
            cached_session: Some(LoadedSessionPayload {
                meta,
                stream_url: state.media_server.stream_url(),
                thumbnail_url,
                detected_language: transcript.detected_language,
                segments: transcript.segments,
                peaks: transcript.peaks,
                clips: transcript.clips,
                custom_clips,
            }),
        });
    }

    let local_path = PathBuf::from(&trimmed);
    if local_path.exists() && local_path.is_file() {
        if !Downloader::is_supported_media_file(&local_path) {
            return Err("Unsupported media format.".to_string());
        }
        let is_video = Downloader::is_video_file(&local_path);
        let p_clone = local_path.clone();
        let duration = tauri::async_runtime::spawn_blocking(move || {
            if is_setup_in_progress() && resolve_ffprobe().is_none() {
                let _ = wait_for_setup(None);
            }
            Downloader::probe_duration(&p_clone).unwrap_or(0.0)
        })
        .await
        .unwrap_or(0.0);
        let title = local_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Local Media")
            .to_string();

        if let Ok(mut sid) = state.current_session_id.lock() {
            *sid = None;
        }
        if let Ok(mut sl) = state.selected_language.lock() {
            *sl = None;
        }
        if let Ok(mut t) = state.video_title.lock() {
            *t = title.clone();
        }
        if let Ok(mut d) = state.total_duration.lock() {
            *d = duration;
        }
        if let Ok(mut su) = state.source_url.lock() {
            *su = None;
        }
        if let Ok(mut vp) = state.video_path.lock() {
            *vp = if is_video { Some(local_path.clone()) } else { None };
        }
        if let Ok(mut ap) = state.audio_path.lock() {
            *ap = Some(local_path.clone());
        }
        state.media_server.set_active_file(Some(local_path));
        let stream_url = state.media_server.stream_url();

        return Ok(AttachCustomMediaResponse {
            title,
            duration,
            stream_url,
            source_url: None,
            cached_session: None,
        });
    }

    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        if let Ok(mut sid) = state.current_session_id.lock() {
            *sid = None;
        }
        if let Ok(mut sl) = state.selected_language.lock() {
            *sl = None;
        }
        if let Ok(mut t) = state.video_title.lock() {
            *t = "Stream URL".to_string();
        }
        if let Ok(mut d) = state.total_duration.lock() {
            *d = 0.0;
        }
        if let Ok(mut vp) = state.video_path.lock() {
            *vp = None;
        }
        if let Ok(mut ap) = state.audio_path.lock() {
            *ap = None;
        }
        if let Ok(mut su) = state.source_url.lock() {
            *su = Some(trimmed.clone());
        }
        state.media_server.set_active_file(None);

        return Ok(AttachCustomMediaResponse {
            title: "Stream URL".to_string(),
            duration: 0.0,
            stream_url: None,
            source_url: Some(trimmed),
            cached_session: None,
        });
    }

    Err("Enter a valid http(s) URL or an existing local media file path.".to_string())
}

#[tauri::command]
fn list_library_sessions(state: State<'_, AppState>) -> LibraryOverview {
    let root = get_library_root(&state);
    let mut overview = list_library(&root);
    for entry in &mut overview.entries {
        entry.thumbnail_url = state.media_server.thumbnail_url(&entry.id);
    }
    overview
}

#[tauri::command]
fn load_library_session(
    state: State<'_, AppState>,
    id: String,
) -> Result<LoadedSessionPayload, String> {
    if state.is_processing.load(Ordering::SeqCst) {
        return Err("Cannot load a saved session while a transcription job is running.".to_string());
    }
    let root = get_library_root(&state);
    let (mut meta, transcript, audio_opt, custom_clips) = load_session_by_id(&root, &id)?;
    let stream_url = populate_state_from_library(&state, &meta, &transcript, audio_opt);
    let thumbnail_url = state.media_server.thumbnail_url(&meta.id);
    meta.thumbnail_url = thumbnail_url.clone();
    AppLogger::info(format!("Loaded session '{}' from library.", meta.title));

    Ok(LoadedSessionPayload {
        meta,
        stream_url,
        thumbnail_url,
        detected_language: transcript.detected_language,
        segments: transcript.segments,
        peaks: transcript.peaks,
        clips: transcript.clips,
        custom_clips,
    })
}

#[tauri::command]
fn save_session_custom_clips(
    state: State<'_, AppState>,
    session_id: String,
    clips: Vec<SavedCustomClip>,
) -> Result<(), String> {
    let root = get_library_root(&state);
    write_session_custom_clips(&root, &session_id, &clips)
}

fn spawn_background_thumbnail_fetch(
    app: AppHandle,
    library_root: PathBuf,
    session_id: String,
    video_id: Option<String>,
    fallback_url: Option<String>,
) {
    thread::spawn(move || {
        let Ok(clean_id) = validate_session_id(&session_id) else {
            return;
        };
        let out_jpg = library_root.join(clean_id).join("thumbnail.jpg");
        if out_jpg.exists() {
            let st = app.state::<AppState>();
            let _ = app.emit(
                "yttcliper://thumbnail",
                ThumbnailReadyPayload {
                    session_id: clean_id.to_string(),
                    thumbnail_url: st.media_server.thumbnail_url(clean_id),
                },
            );
            return;
        }
        if Downloader::fetch_youtube_thumbnail_to_file(
            video_id.as_deref(),
            fallback_url.as_deref(),
            &out_jpg,
        )
        .is_ok()
        {
            let _ = update_session_thumbnail(&library_root, clean_id, "thumbnail.jpg");
            let st = app.state::<AppState>();
            let thumb_url = st.media_server.thumbnail_url(clean_id);
            let _ = app.emit(
                "yttcliper://thumbnail",
                ThumbnailReadyPayload {
                    session_id: clean_id.to_string(),
                    thumbnail_url: thumb_url,
                },
            );
        }
    });
}

#[tauri::command]
fn ensure_session_thumbnail(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Option<String>, String> {
    let clean_id = validate_session_id(&session_id)?.to_string();
    let library_root = get_library_root(&state);
    let settings = read_settings_from_disk(&library_root);
    if !settings.load_thumbnails {
        return Ok(None);
    }

    if let Some(existing) = state.media_server.thumbnail_url(&clean_id) {
        return Ok(Some(existing));
    }

    let meta_path = library_root.join(&clean_id).join("meta.json");
    let meta_str = std::fs::read_to_string(&meta_path)
        .map_err(|e| format!("Failed to read meta.json: {}", e))?;
    let meta: LibraryMeta = serde_json::from_str(&meta_str)
        .map_err(|e| format!("Failed to parse meta.json: {}", e))?;

    let video_id = meta
        .video_id
        .or_else(|| meta.source_url.as_deref().and_then(extract_youtube_video_id));
    if video_id.is_none() {
        return Ok(None);
    }

    spawn_background_thumbnail_fetch(app, library_root, clean_id, video_id, None);
    Ok(None)
}

#[tauri::command]
fn unload_session(state: State<'_, AppState>) -> Result<(), String> {
    if state.is_processing.load(Ordering::SeqCst) {
        return Err("Cannot unload session while a transcription job is running.".to_string());
    }
    state.media_server.set_active_file(None);
    if let Ok(mut sid) = state.current_session_id.lock() {
        *sid = None;
    }
    if let Ok(mut cid) = state.channel_id.lock() {
        *cid = None;
    }
    if let Ok(mut ap) = state.audio_path.lock() {
        *ap = None;
    }
    if let Ok(mut vp) = state.video_path.lock() {
        *vp = None;
    }
    if let Ok(mut su) = state.source_url.lock() {
        *su = None;
    }
    if let Ok(mut segs) = state.segments.lock() {
        segs.clear();
    }
    if let Ok(mut pks) = state.peaks.lock() {
        pks.clear();
    }
    if let Ok(mut cls) = state.clips.lock() {
        cls.clear();
    }
    if let Ok(mut vt) = state.video_title.lock() {
        vt.clear();
    }
    if let Ok(mut lang) = state.detected_language.lock() {
        *lang = None;
    }
    if let Ok(mut sl) = state.selected_language.lock() {
        *sl = None;
    }
    if let Ok(mut dur) = state.total_duration.lock() {
        *dur = 0.0;
    }
    AppLogger::info("Unloaded active session from memory (library files preserved).");
    Ok(())
}

#[tauri::command]
fn delete_library_audio(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let clean_id = validate_session_id(&id)?;
    let root = get_library_root(&state);
    let session_dir = root.join(clean_id);
    let deleted_audio_path = find_session_audio_file(&session_dir);
    if let Ok(mut ap) = state.audio_path.lock() {
        if ap
            .as_ref()
            .is_some_and(|p| deleted_audio_path.as_ref() == Some(p) || p.starts_with(&session_dir))
        {
            *ap = None;
            state.media_server.set_active_file(None);
        }
    }
    delete_session_audio(&root, clean_id)
}

#[tauri::command]
fn delete_library_session(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let clean_id = validate_session_id(&id)?;
    let root = get_library_root(&state);
    let session_dir = root.join(clean_id);
    let session_audio = find_session_audio_file(&session_dir);
    if let Ok(mut ap) = state.audio_path.lock() {
        if ap
            .as_ref()
            .is_some_and(|p| session_audio.as_ref() == Some(p) || p.starts_with(&session_dir))
        {
            *ap = None;
            state.media_server.set_active_file(None);
        }
    }
    if let Ok(mut sid) = state.current_session_id.lock() {
        if sid.as_deref() == Some(clean_id) {
            *sid = None;
        }
    }
    delete_session(&root, clean_id)
}

#[tauri::command]
fn reveal_library_folder(state: State<'_, AppState>) -> Result<String, String> {
    let root = get_library_root(&state);
    std::fs::create_dir_all(&root)
        .map_err(|e| format!("Failed to prepare library folder: {}", e))?;

    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg(&root)
            .spawn()
            .map_err(|e| format!("Failed to open Explorer: {}", e))?;
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(&root).spawn();
    }

    Ok(root.to_string_lossy().to_string())
}

#[tauri::command]
fn read_clipboard() -> Result<String, String> {
    let mut cb = Clipboard::new().map_err(|e| format!("Clipboard unavailable: {}", e))?;
    cb.get_text()
        .map_err(|e| format!("Failed to read clipboard: {}", e))
}

#[tauri::command]
fn copy_to_clipboard(text: String) -> Result<(), String> {
    let mut cb = Clipboard::new().map_err(|e| format!("Clipboard unavailable: {}", e))?;
    cb.set_text(text)
        .map_err(|e| format!("Failed to write clipboard: {}", e))
}

#[tauri::command]
fn format_transcript_txt(
    segments: Vec<Segment>,
    peaks: Vec<AudioPeak>,
    include_segment_timestamps: bool,
    include_peaks: bool,
) -> String {
    Exporter::transcript_to_txt(
        &segments,
        &peaks,
        include_segment_timestamps,
        include_peaks,
    )
}

#[tauri::command]
async fn save_transcript_txt(
    segments: Vec<Segment>,
    peaks: Vec<AudioPeak>,
    include_segment_timestamps: bool,
    include_peaks: bool,
    default_title: String,
    language: Option<String>,
) -> Result<Option<String>, String> {
    let export_segments = if language
        .as_deref()
        .is_some_and(|l| l.trim().eq_ignore_ascii_case("hinglish"))
    {
        convert_segments_to_hinglish(&segments)
    } else {
        segments
    };
    let txt = Exporter::transcript_to_txt(
        &export_segments,
        &peaks,
        include_segment_timestamps,
        include_peaks,
    );
    if txt.trim().is_empty() {
        return Err("No transcript available to save.".to_string());
    }

    let clean_stem: String = default_title
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == ' ')
        .collect();
    let stem = clean_stem.trim();
    let default_name = format!(
        "{}_transcript.txt",
        if stem.is_empty() { "audio" } else { stem }
    );

    tauri::async_runtime::spawn_blocking(move || {
        let picked = rfd::FileDialog::new()
            .set_title("Save Transcript As Text File")
            .add_filter("Text File (*.txt)", &["txt"])
            .set_file_name(&default_name)
            .save_file();

        match picked {
            Some(path) => {
                Exporter::save_to_file(&path, &txt).map_err(|e| {
                    AppLogger::error(
                        format!("Failed to save transcript to {}", path.display()),
                        Some(e.to_string()),
                    );
                    format!("Failed to save file: {}", e)
                })?;
                AppLogger::info(format!("Saved transcript to: {}", path.display()));
                Ok(Some(path.to_string_lossy().to_string()))
            }
            None => Ok(None),
        }
    })
    .await
    .map_err(|e| format!("Save dialog error: {}", e))?
}

#[tauri::command]
async fn save_transcript_srt(
    segments: Vec<Segment>,
    default_title: String,
    language: Option<String>,
) -> Result<Option<String>, String> {
    if segments.is_empty() {
        return Err("No transcript segments available for SRT export.".to_string());
    }

    let export_segments = if language
        .as_deref()
        .is_some_and(|l| l.trim().eq_ignore_ascii_case("hinglish"))
    {
        convert_segments_to_hinglish(&segments)
    } else {
        segments
    };
    let srt = Exporter::transcript_to_srt(&export_segments);
    let clean_stem: String = default_title
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == ' ')
        .collect();
    let stem = clean_stem.trim();
    let default_name = format!(
        "{}_subtitles.srt",
        if stem.is_empty() { "transcript" } else { stem }
    );

    tauri::async_runtime::spawn_blocking(move || {
        let picked = rfd::FileDialog::new()
            .set_title("Save Subtitles As SRT")
            .add_filter("Subtitles (*.srt)", &["srt"])
            .set_file_name(&default_name)
            .save_file();

        match picked {
            Some(path) => {
                Exporter::save_to_file(&path, &srt)
                    .map_err(|e| format!("Failed to save SRT: {}", e))?;
                AppLogger::info(format!("Saved SRT subtitles to: {}", path.display()));
                Ok(Some(path.to_string_lossy().to_string()))
            }
            None => Ok(None),
        }
    })
    .await
    .map_err(|e| format!("Save SRT dialog error: {}", e))?
}

fn sanitize_filename(raw: &str, fallback: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '-' || c == ' ' {
                c
            } else {
                ' '
            }
        })
        .collect();
    let trimmed = clean.split_whitespace().collect::<Vec<_>>().join("_");
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn aspect_suffix(aspect: ClipAspectRatio) -> &'static str {
    match aspect {
        ClipAspectRatio::Portrait9x16 => "9x16",
        ClipAspectRatio::Portrait9x16Cam => "9x16_cam",
        ClipAspectRatio::Square1x1 => "1x1",
        ClipAspectRatio::Landscape16x9 => "16x9",
    }
}

#[tauri::command]
async fn extract_clip_frame(
    state: State<'_, AppState>,
    start_sec: f64,
) -> Result<ClipFramePreview, String> {
    let video_path = state.video_path.lock().ok().and_then(|g| g.clone());
    let source_url = state.source_url.lock().ok().and_then(|g| g.clone());

    tauri::async_runtime::spawn_blocking(move || {
        if is_setup_in_progress() {
            let _ = wait_for_setup(None);
        }
        extract_clip_frame_preview(video_path.as_deref(), source_url.as_deref(), start_sec)
    })
    .await
    .map_err(|e| format!("Frame extraction task error: {}", e))?
}

#[tauri::command]
async fn export_clip(
    app: AppHandle,
    state: State<'_, AppState>,
    start_sec: f64,
    end_sec: f64,
    aspect_ratio: ClipAspectRatio,
    webcam_position: Option<WebcamPosition>,
    webcam_crop: Option<WebcamCropRect>,
    burn_captions: Option<bool>,
    custom_captions: Option<Vec<CustomCaptionCue>>,
    caption_style: Option<CaptionStyleConfig>,
    title: String,
) -> Result<Option<String>, String> {
    if state.is_processing.load(Ordering::SeqCst) {
        return Err("Wait for transcription to finish so GPU VRAM is released before exporting.".to_string());
    }
    if !start_sec.is_finite() || !end_sec.is_finite() || end_sec <= start_sec + 0.5 {
        return Err("Clip end time must be greater than start time.".to_string());
    }

    let video_path = state.video_path.lock().ok().and_then(|g| g.clone());
    let audio_path = state.audio_path.lock().ok().and_then(|g| g.clone());
    let source_url = state.source_url.lock().ok().and_then(|g| g.clone());
    let use_captions = burn_captions.unwrap_or(false);
    let has_custom_cues = custom_captions.is_some();
    let caption_segments = if use_captions && !has_custom_cues {
        state.segments.lock().map(|s| s.clone()).unwrap_or_default()
    } else {
        Vec::new()
    };
    let caption_language = if use_captions && !has_custom_cues {
        state
            .selected_language
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .or_else(|| state.detected_language.lock().ok().and_then(|g| g.clone()))
    } else {
        None
    };

    let safe_name = sanitize_filename(&title, "ai_youtube_cliper");
    let default_name = format!("{}_{}.mp4", safe_name, aspect_suffix(aspect_ratio));

    tauri::async_runtime::spawn_blocking(move || {
        let picked = rfd::FileDialog::new()
            .set_title("Export Clean Clip (.mp4)")
            .add_filter("MP4 Video (*.mp4)", &["mp4"])
            .set_file_name(&default_name)
            .save_file();

        let Some(out_path) = picked else {
            return Ok(None);
        };

        let dl_id = format!(
            "clip-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        );
        let dl_title = if title.trim().is_empty() {
            "YouTube Clip".to_string()
        } else {
            format!("Clip: {}", title.trim())
        };
        let cb = make_clip_download_cb(app, dl_id, dl_title);

        cb(YtdlpProgressUpdate {
            status: DownloadStatus::Starting,
            progress: 0.0,
            downloaded_bytes: None,
            total_bytes: None,
            speed: None,
            eta: None,
            message: if is_setup_in_progress() {
                "Finishing initial tool setup...".to_string()
            } else {
                "Queued for export...".to_string()
            },
        });

        if is_setup_in_progress() {
            let _ = wait_for_setup(None);
            cb(YtdlpProgressUpdate {
                status: DownloadStatus::Starting,
                progress: 0.0,
                downloaded_bytes: None,
                total_bytes: None,
                speed: None,
                eta: None,
                message: "Queued for export...".to_string(),
            });
        }

        let _permit = export_semaphore().acquire();

        export_clip_video(
            video_path.as_deref(),
            audio_path.as_deref(),
            source_url.as_deref(),
            start_sec,
            end_sec,
            aspect_ratio,
            webcam_position.unwrap_or_default(),
            webcam_crop,
            use_captions,
            &caption_segments,
            caption_language.as_deref(),
            custom_captions.as_deref(),
            caption_style.as_ref(),
            &out_path,
            Some(cb),
        )?;

        Ok(Some(out_path.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| format!("Clip export task error: {}", e))?
}

fn try_writable_library_dir(candidate: &PathBuf) -> bool {
    if std::fs::create_dir_all(candidate).is_err() {
        return false;
    }
    let probe = candidate.join(format!(".write_probe_{}", std::process::id()));
    match std::fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn resolve_library_dir_with(
    exe_parent: Option<&std::path::Path>,
    app_data_dir: Option<&std::path::Path>,
) -> PathBuf {
    if let Some(parent) = exe_parent {
        if !is_installed_app_dir(Some(parent)) {
            let portable_lib = parent.join("library");
            if try_writable_library_dir(&portable_lib) {
                return portable_lib;
            }
        }
    }

    let fallback = app_data_dir
        .map(|d| d.join("library"))
        .unwrap_or_else(|| resolve_data_dir().join("library"));
    let _ = std::fs::create_dir_all(&fallback);
    fallback
}

fn resolve_library_dir(app_data_dir: Option<PathBuf>) -> PathBuf {
    let exe_parent = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    resolve_library_dir_with(exe_parent.as_deref(), app_data_dir.as_deref())
}

#[tauri::command]
async fn update_ytdlp() -> Result<String, String> {
    AppLogger::info("Starting non-blocking yt-dlp update...");
    tauri::async_runtime::spawn_blocking(Downloader::update_ytdlp)
        .await
        .map_err(|e| format!("yt-dlp update task failed: {}", e))?
}

#[tauri::command]
async fn update_app() -> Result<AppUpdateReport, String> {
    AppLogger::info("Running unified app & yt-dlp update check...");
    tauri::async_runtime::spawn_blocking(|| {
        let ytdlp_res = Downloader::update_ytdlp();
        let current_ver = env!("CARGO_PKG_VERSION").to_string();
        let repo_configured = !APP_UPDATE_GITHUB_REPO.trim().is_empty();

        let ytdlp_status = match ytdlp_res {
            Ok(msg) => {
                if msg.to_ascii_lowercase().contains("up-to-date")
                    || msg.to_ascii_lowercase().contains("up to date")
                    || msg.to_ascii_lowercase().contains("already satisfied")
                {
                    "yt-dlp up to date".to_string()
                } else {
                    format!("yt-dlp updated ({})", msg)
                }
            }
            Err(e) => return Err(e),
        };

        if !repo_configured {
            let summary = format!("{} • App GitHub repo not linked yet", ytdlp_status);
            AppLogger::info(&summary);
            return Ok(AppUpdateReport {
                ytdlp_status,
                app_current_version: current_ver,
                app_latest_version: None,
                app_update_available: false,
                release_url: None,
                repo_configured: false,
                summary,
            });
        }

        match Downloader::check_github_release(APP_UPDATE_GITHUB_REPO, &current_ver) {
            Ok((latest_opt, available, release_url)) => {
                let summary = match (&latest_opt, available) {
                    (Some(lat), true) => format!(
                        "{} • App update available: {} (current v{})",
                        ytdlp_status, lat, current_ver
                    ),
                    (Some(lat), false) => format!(
                        "{} • App v{} is up to date (latest {})",
                        ytdlp_status, current_ver, lat
                    ),
                    (None, _) => format!(
                        "{} • No published GitHub releases found yet",
                        ytdlp_status
                    ),
                };
                AppLogger::info(&summary);
                Ok(AppUpdateReport {
                    ytdlp_status,
                    app_current_version: current_ver,
                    app_latest_version: latest_opt,
                    app_update_available: available,
                    release_url,
                    repo_configured: true,
                    summary,
                })
            }
            Err(e) => {
                let summary = format!("{} • App release check failed: {}", ytdlp_status, e);
                AppLogger::warn(&summary);
                Ok(AppUpdateReport {
                    ytdlp_status,
                    app_current_version: current_ver,
                    app_latest_version: None,
                    app_update_available: false,
                    release_url: None,
                    repo_configured: true,
                    summary,
                })
            }
        }
    })
    .await
    .map_err(|e| format!("App update task failed: {}", e))?
}

#[tauri::command]
fn get_logs() -> LogsResponse {
    let logger = AppLogger::global();
    LogsResponse {
        entries: logger.get_entries(),
        error_count: logger.error_count(),
    }
}

#[tauri::command]
fn get_cmd_logs() -> Vec<CmdLogLinePayload> {
    AppLogger::global().get_cmd_lines()
}

#[tauri::command]
fn clear_logs() {
    AppLogger::global().clear();
    AppLogger::info("Activity logs cleared by user.");
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_nav_layout")]
    pub nav_layout: String,
    #[serde(default = "default_load_thumbnails")]
    pub load_thumbnails: bool,
}

fn default_theme() -> String {
    "vibe".to_string()
}

fn default_nav_layout() -> String {
    "top".to_string()
}

fn default_load_thumbnails() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            nav_layout: default_nav_layout(),
            load_thumbnails: default_load_thumbnails(),
        }
    }
}

fn resolve_settings_path(library_root: &PathBuf) -> PathBuf {
    library_root
        .parent()
        .map(|p| p.join("settings.json"))
        .unwrap_or_else(|| library_root.join("settings.json"))
}

fn normalize_theme(raw: &str) -> String {
    if raw.trim().eq_ignore_ascii_case("dark") {
        "dark".to_string()
    } else {
        "vibe".to_string()
    }
}

fn normalize_nav_layout(raw: &str) -> String {
    if raw.trim().eq_ignore_ascii_case("left") {
        "left".to_string()
    } else {
        "top".to_string()
    }
}

fn read_settings_from_disk(library_root: &PathBuf) -> AppSettings {
    let path = resolve_settings_path(library_root);
    if let Ok(content) = std::fs::read_to_string(&path) {
        if let Ok(mut parsed) = serde_json::from_str::<AppSettings>(&content) {
            parsed.theme = normalize_theme(&parsed.theme);
            parsed.nav_layout = normalize_nav_layout(&parsed.nav_layout);
            return parsed;
        }
    }
    AppSettings::default()
}

#[tauri::command]
fn get_app_settings(state: State<'_, AppState>) -> AppSettings {
    let lib_root = get_library_root(&state);
    read_settings_from_disk(&lib_root)
}

#[tauri::command]
fn save_app_settings(state: State<'_, AppState>, settings: AppSettings) -> Result<AppSettings, String> {
    let lib_root = get_library_root(&state);
    let path = resolve_settings_path(&lib_root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create settings directory: {}", e))?;
    }
    let normalized = AppSettings {
        theme: normalize_theme(&settings.theme),
        nav_layout: normalize_nav_layout(&settings.nav_layout),
        load_thumbnails: settings.load_thumbnails,
    };
    let json = serde_json::to_string_pretty(&normalized)
        .map_err(|e| format!("Failed to serialize settings.json: {}", e))?;
    std::fs::write(&path, json)
        .map_err(|e| format!("Failed to write settings.json: {}", e))?;
    Ok(normalized)
}

#[tauri::command]
fn export_logs_text() -> String {
    AppLogger::global().export_text()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    install_panic_hook();
    AppLogger::info_keyed(
        "app_init",
        "AI YouTube Cliper initialized (Auto-Clip + Portable Library Studio).",
    );

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .setup(|app| {
            AppLogger::global().set_app_handle(app.handle().clone());
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.maximize();
            }
            let app_data = app.path().app_data_dir().ok();
            let resource_dir = app.path().resource_dir().ok();
            init_runtime_paths(app_data.clone(), resource_dir);
            let bin_dir = init_bin_dir(app_data.clone());
            let lib_dir = resolve_library_dir(app_data);
            AppLogger::info_keyed(
                "library_dir",
                format!("Library folder ready: {}", lib_dir.display()),
            );
            AppLogger::info_keyed(
                "bin_dir",
                format!("Portable tools folder ready: {}", bin_dir.display()),
            );
            let state = app.state::<AppState>();
            state.media_server.set_library_dir(lib_dir.clone());
            if let Ok(mut guard) = state.library_dir.lock() {
                *guard = lib_dir;
            }
            start_background_tool_setup(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            invoke_action,
            probe_environment,
            inspect_local_file,
            pick_media_file,
            pick_and_read_txt_file,
            start_transcription,
            stop_transcription,
            find_more_clips,
            delete_auto_clips,
            reprocess_clips_audio,
            attach_custom_media_source,
            list_library_sessions,
            load_library_session,
            save_session_custom_clips,
            ensure_session_thumbnail,
            unload_session,
            delete_library_audio,
            delete_library_session,
            reveal_library_folder,
            read_clipboard,
            copy_to_clipboard,
            format_transcript_txt,
            save_transcript_txt,
            save_transcript_srt,
            extract_clip_frame,
            export_clip,
            get_media_stream_url,
            get_tools_setup_status,
            report_frontend_error,
            get_logs,
            get_cmd_logs,
            clear_logs,
            export_logs_text,
            get_app_settings,
            save_app_settings,
            update_ytdlp,
            update_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building AI YouTube Cliper Tauri application")
        .run(|app_handle, event| {
            if let RunEvent::Exit = event {
                let state = app_handle.state::<AppState>();
                if let Ok(guard) = state.cancel_token.lock() {
                    if let Some(token) = guard.as_ref() {
                        token.cancel();
                    }
                }
            }
        });
}

#[cfg(test)]
mod lib_tests {
    use super::*;

    #[test]
    fn test_portable_write_probe_and_fallback() {
        let tmp = std::env::temp_dir().join(format!(
            "aiclip_portable_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        let writable = tmp.join("library");
        assert!(try_writable_library_dir(&writable));
        assert!(writable.exists());

        let pf_dir = std::path::PathBuf::from(r"C:\Program Files\AI YouTube Cliper");
        let resolved_lib = resolve_library_dir_with(Some(&pf_dir), Some(&tmp));
        assert_eq!(resolved_lib, tmp.join("library"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
