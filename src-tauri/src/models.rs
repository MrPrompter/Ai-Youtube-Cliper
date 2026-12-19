use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use serde::{Deserialize, Serialize};

/// Applies CREATE_NO_WINDOW (0x08000000) + BELOW_NORMAL_PRIORITY_CLASS (0x00004000)
/// on Windows so utility subprocesses never spike CPU or steal foreground responsiveness.
pub fn apply_low_priority_no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x00004000;
        cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Word {
    pub word: String,
    pub start: f64,
    pub end: f64,
    pub start_formatted: Option<String>,
    pub end_formatted: Option<String>,
    pub probability: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Segment {
    pub id: usize,
    pub start: f64,
    pub end: f64,
    pub start_formatted: String,
    pub end_formatted: String,
    pub text: String,
    #[serde(default)]
    pub words: Vec<Word>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_streamer: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streamer_score: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptionResult {
    pub audio_file: String,
    pub detected_language: Option<String>,
    pub total_duration: f64,
    pub formatted_duration: String,
    pub segments_count: usize,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioPeak {
    pub timestamp_sec: f64,
    pub timestamp_formatted: String,
    pub intensity: f32, // 0.0 to 1.0
    pub peak_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streamer_confidence: Option<f32>,
}

impl AudioPeak {
    /// Formats the audio peak as a bracketed marker with its timestamp for inline transcript display.
    pub fn to_bracket_text(&self) -> String {
        format!(
            "[Audio Peak @ {} - {} ({:.0}%)]",
            self.timestamp_formatted,
            self.peak_type,
            self.intensity * 100.0
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipAspectRatio {
    #[serde(rename = "9:16")]
    Portrait9x16,
    #[serde(rename = "9:16+cam")]
    Portrait9x16Cam,
    #[serde(rename = "1:1")]
    Square1x1,
    #[serde(rename = "16:9")]
    Landscape16x9,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WebcamPosition {
    TopLeft,
    MidLeft,
    #[default]
    BottomLeft,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WebcamCropRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cam_out_h: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClipFramePreview {
    pub data_url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCaptionCue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionStyleConfig {
    pub font_size: u32,
    pub bold: bool,
    pub text_color: String,
    pub outline_color: String,
    pub outline_width: f32,
    pub shadow: f32,
    pub background_box: bool,
    pub background_color: String,
    pub background_opacity: f32,
    pub vertical_position: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipCandidate {
    pub id: String,
    pub title: String,
    pub peak_energy: f32,
    pub words_per_sec: f32,
    pub start_sec: f64,
    pub end_sec: f64,
    pub duration_sec: f64,
    pub preview_text: String,
    pub hook_tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedCustomClip {
    #[serde(flatten)]
    pub candidate: ClipCandidate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_delta: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_delta: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<ClipAspectRatio>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webcam_position: Option<WebcamPosition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webcam_crop: Option<WebcamCropRect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub burn_captions: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProcessingTiming {
    pub download_secs: f64,
    pub peak_detection_secs: f64,
    pub transcription_secs: f64,
    pub total_secs: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryMeta {
    pub id: String,
    pub title: String,
    pub source_kind: String, // "youtube" | "url" | "local"
    pub source_url: Option<String>,
    pub video_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    pub local_file_path: Option<String>,
    pub created_at: String,
    pub total_duration: f64,
    pub detected_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_language: Option<String>,
    pub segments_count: usize,
    pub peaks_count: usize,
    pub clips_count: usize,
    pub has_audio: bool,
    pub has_transcript: bool,
    pub audio_size_bytes: u64,
    pub transcript_size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
    pub timing: ProcessingTiming,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryTranscriptData {
    pub detected_language: Option<String>,
    pub total_duration: f64,
    pub segments: Vec<Segment>,
    pub peaks: Vec<AudioPeak>,
    pub clips: Vec<ClipCandidate>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryOverview {
    pub folder_path: String,
    pub total_audio_bytes: u64,
    pub total_transcript_bytes: u64,
    pub entries: Vec<LibraryMeta>,
}

/// Shared cancellation handle that flags cancellation and terminates any active child process tree.
#[derive(Debug, Default)]
pub struct CancellationToken {
    cancelled: AtomicBool,
    cancel_emitted: AtomicBool,
    active_child_pid: Mutex<Option<u32>>,
}

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Claims the one-time right to emit a Cancelled event for this token.
    /// Returns true for the first caller, false for subsequent callers.
    pub fn try_claim_cancel_emit(&self) -> bool {
        !self.cancel_emitted.swap(true, Ordering::SeqCst)
    }

    pub fn set_child_pid(&self, pid: Option<u32>) {
        if let Ok(mut guard) = self.active_child_pid.lock() {
            *guard = pid;
        }
        if pid.is_some() && self.is_cancelled() {
            self.kill_active_child();
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.kill_active_child();
    }

    fn kill_active_child(&self) {
        let pid_opt = self.active_child_pid.lock().ok().and_then(|mut g| g.take());
        if let Some(pid) = pid_opt {
            #[cfg(windows)]
            {
                let mut cmd = Command::new("taskkill");
                cmd.args(["/F", "/T", "/PID", &pid.to_string()]);
                apply_low_priority_no_window(&mut cmd);
                let _ = cmd.output();
            }
            #[cfg(not(windows))]
            {
                let _ = Command::new("kill")
                    .args(["-9", &pid.to_string()])
                    .output();
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhisperModelChoice {
    #[serde(rename = "large-v3-turbo")]
    LargeV3Turbo,
    #[serde(rename = "large-v3")]
    LargeV3,
    #[serde(rename = "medium")]
    Medium,
    #[serde(rename = "small")]
    Small,
}

impl WhisperModelChoice {
    pub fn from_model_name(name: &str) -> Self {
        match name.trim() {
            "large-v3" => WhisperModelChoice::LargeV3,
            "medium" => WhisperModelChoice::Medium,
            "small" => WhisperModelChoice::Small,
            _ => WhisperModelChoice::LargeV3Turbo,
        }
    }

    pub fn model_name(&self) -> &'static str {
        match self {
            WhisperModelChoice::LargeV3Turbo => "large-v3-turbo",
            WhisperModelChoice::LargeV3 => "large-v3",
            WhisperModelChoice::Medium => "medium",
            WhisperModelChoice::Small => "small",
        }
    }
}

pub fn format_file_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{} bytes", bytes)
    }
}

/// Formats seconds as MM:SS (< 1h) or HH:MM:SS (>= 1h) for compact UI counters.
pub fn format_seconds(seconds: f64) -> String {
    let safe = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
    let total_secs = safe as u64;
    let hrs = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hrs > 0 {
        format!("{:02}:{:02}:{:02}", hrs, mins, secs)
    } else {
        format!("{:02}:{:02}", mins, secs)
    }
}

/// Formats seconds as mm:ss.s for precise stage processing telemetry.
pub fn format_duration_mmss_tenths(seconds: f64) -> String {
    let clamped = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
    let mins = (clamped / 60.0).floor() as u64;
    let rem = clamped - (mins as f64 * 60.0);
    format!("{:02}:{:04.1}", mins, rem)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStatus {
    Starting,
    Downloading,
    Processing,
    Completed,
    Cancelled,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadProgressPayload {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub status: DownloadStatus,
    pub progress: f32,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed: Option<String>,
    pub eta: Option<String>,
    pub message: String,
}

/// Formats seconds consistently as HH:MM:SS for transcript and peak markers.
pub fn format_hms(seconds: f64) -> String {
    let safe = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
    let total_secs = safe as u64;
    let hrs = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    format!("{:02}:{:02}:{:02}", hrs, mins, secs)
}
