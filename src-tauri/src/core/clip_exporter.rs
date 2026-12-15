use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::core::bin_manager::{ffmpeg_command, ffprobe_command, ytdlp_command};
use crate::core::downloader::{run_ytdlp_streaming, YtdlpProgressUpdate, YTDLP_PROGRESS_ARGS};
use crate::core::library::extract_youtube_video_id;
use crate::core::whisper_worker::{probe_ffmpeg_hw_encoders, probe_gpu_status, GpuVendor};
use crate::logger::AppLogger;
use crate::models::{
    apply_low_priority_no_window, format_hms, ClipAspectRatio, ClipFramePreview, DownloadStatus,
    WebcamCropRect, WebcamPosition,
};

static TEMP_CLIP_COUNTER: AtomicU64 = AtomicU64::new(1);

const MAX_CONCURRENT_EXPORTS: usize = 3;
const STREAM_URL_TTL: Duration = Duration::from_secs(3 * 3600);
const BEST_VIDEO_FORMAT_SPEC: &str = "bestvideo[vcodec^=av01]/bestvideo[vcodec^=vp9]/bestvideo/best";
const BEST_AUDIO_FORMAT_SPEC: &str = "bestaudio[ext=m4a]/bestaudio/best";

/// Bounded counting semaphore capping concurrent FFmpeg/download clip export jobs at 3.
pub struct ExportSemaphore {
    state: Mutex<usize>,
    cvar: Condvar,
    max: usize,
}

impl ExportSemaphore {
    pub fn new(max: usize) -> Self {
        Self {
            state: Mutex::new(0),
            cvar: Condvar::new(),
            max,
        }
    }

    pub fn acquire(&self) -> ExportPermit<'_> {
        let mut active = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while *active >= self.max {
            active = self.cvar.wait(active).unwrap_or_else(|e| e.into_inner());
        }
        *active += 1;
        ExportPermit { sem: self }
    }
}

pub struct ExportPermit<'a> {
    sem: &'a ExportSemaphore,
}

impl Drop for ExportPermit<'_> {
    fn drop(&mut self) {
        let mut active = self.sem.state.lock().unwrap_or_else(|e| e.into_inner());
        *active = active.saturating_sub(1);
        self.sem.cvar.notify_one();
    }
}

static EXPORT_SEMAPHORE: OnceLock<ExportSemaphore> = OnceLock::new();

pub fn export_semaphore() -> &'static ExportSemaphore {
    EXPORT_SEMAPHORE.get_or_init(|| ExportSemaphore::new(MAX_CONCURRENT_EXPORTS))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamProbeInfo {
    pub video_codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub audio_codec: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CachedStreamEntry {
    pub video_url: String,
    pub audio_url: Option<String>,
    pub probe: StreamProbeInfo,
    pub resolved_at: Instant,
}

struct SessionStreamCache {
    entries: Mutex<HashMap<String, CachedStreamEntry>>,
    key_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl SessionStreamCache {
    fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            key_locks: Mutex::new(HashMap::new()),
        }
    }

    fn key_lock(&self, key: &str) -> Arc<Mutex<()>> {
        let mut locks = self.key_locks.lock().unwrap_or_else(|e| e.into_inner());
        Arc::clone(
            locks
                .entry(key.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    fn get_fresh(&self, key: &str, ttl: Duration) -> Option<CachedStreamEntry> {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get(key) {
            if entry.resolved_at.elapsed() < ttl {
                return Some(entry.clone());
            }
            guard.remove(key);
        }
        None
    }

    fn insert(&self, key: String, entry: CachedStreamEntry) {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(key, entry);
    }

    fn invalidate(&self, key: &str) {
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(key);
    }
}

static SESSION_STREAM_CACHE: OnceLock<SessionStreamCache> = OnceLock::new();

fn stream_cache() -> &'static SessionStreamCache {
    SESSION_STREAM_CACHE.get_or_init(SessionStreamCache::new)
}

/// Computes the canonical cache key for a source URL (per YouTube video ID, or exact URL).
pub fn stream_cache_key(source_url: &str) -> String {
    let trimmed = source_url.trim();
    if let Some(vid) = extract_youtube_video_id(trimmed) {
        format!("yt:{}", vid)
    } else {
        format!("url:{}", trimmed)
    }
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn parse_jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 3 < data.len() {
        if data[i] != 0xFF {
            i += 1;
            continue;
        }
        while i < data.len() && data[i] == 0xFF {
            i += 1;
        }
        if i >= data.len() {
            break;
        }
        let marker = data[i];
        i += 1;
        if marker == 0xD8 || marker == 0xD9 || (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            continue;
        }
        if i + 1 >= data.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([data[i], data[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > data.len() {
            break;
        }
        let is_sof = matches!(
            marker,
            0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF
        );
        if is_sof && seg_len >= 7 {
            let h = u16::from_be_bytes([data[i + 3], data[i + 4]]) as u32;
            let w = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        }
        i += seg_len;
    }
    None
}

fn sanitize_webcam_crop(crop: WebcamCropRect) -> WebcamCropRect {
    let w = if crop.w.is_finite() { crop.w.clamp(0.05, 1.0) } else { 0.28 };
    let h = if crop.h.is_finite() { crop.h.clamp(0.05, 1.0) } else { 0.35 };
    let x = if crop.x.is_finite() {
        crop.x.clamp(0.0, (1.0 - w).max(0.0))
    } else {
        0.0
    };
    let y = if crop.y.is_finite() {
        crop.y.clamp(0.0, (1.0 - h).max(0.0))
    } else {
        (1.0 - h).max(0.0)
    };
    let cam_out_h = crop
        .cam_out_h
        .map(|ch| (ch.clamp(240, 1120)) & !1);
    WebcamCropRect { x, y, w, h, cam_out_h }
}

fn run_ytdlp_get_url(source_url: &str, format_spec: &str) -> Result<String, String> {
    let (mut ytdlp, standalone) = ytdlp_command();
    ytdlp.args([
        "-g",
        "-f",
        format_spec,
        "--no-playlist",
        "--no-warnings",
        source_url,
    ]);
    AppLogger::emit_cmd_line(
        "CMD",
        "info",
        format!(
            "{} -g -f \"{}\" --no-playlist --no-warnings \"{}\"",
            if standalone { "yt-dlp" } else { "python -m yt_dlp" },
            format_spec,
            source_url
        ),
    );
    apply_low_priority_no_window(&mut ytdlp);

    let out = ytdlp
        .output()
        .map_err(|e| format!("Failed to invoke yt-dlp stream resolver: {}", e))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "yt-dlp could not resolve stream URL: {}",
            err.trim()
        ));
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    stdout
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.to_string())
        .ok_or_else(|| "yt-dlp returned an empty stream URL".to_string())
}

fn is_http_url(spec: &str) -> bool {
    spec.starts_with("http://") || spec.starts_with("https://")
}

/// Probes video/audio codec names and dimensions via `ffprobe` for CUVID crop & audio copy decisions.
pub fn probe_media_streams(input_spec: &str) -> StreamProbeInfo {
    let mut cmd = ffprobe_command();
    cmd.arg("-v").arg("error");
    if is_http_url(input_spec) {
        cmd.args([
            "-reconnect",
            "1",
            "-reconnect_streamed",
            "1",
            "-reconnect_delay_max",
            "5",
        ]);
    }
    cmd.args([
        "-show_entries",
        "stream=codec_type,codec_name,width,height",
        "-of",
        "csv=p=0",
        input_spec,
    ]);
    apply_low_priority_no_window(&mut cmd);

    let Ok(out) = cmd.output() else {
        return StreamProbeInfo::default();
    };
    if !out.status.success() {
        return StreamProbeInfo::default();
    }
    parse_ffprobe_csv(&String::from_utf8_lossy(&out.stdout))
}

fn parse_ffprobe_csv(csv: &str) -> StreamProbeInfo {
    let mut info = StreamProbeInfo::default();
    for line in csv.lines().map(str::trim).filter(|l| !l.is_empty()) {
        // Format: codec_name,codec_type[,width,height]
        let parts: Vec<&str> = line.split(',').map(str::trim).collect();
        if parts.len() < 2 {
            continue;
        }
        let codec_name = parts[0];
        let codec_type = parts[1];
        if codec_type == "video" && info.video_codec.is_none() {
            if !codec_name.is_empty() && codec_name != "N/A" {
                info.video_codec = Some(codec_name.to_ascii_lowercase());
            }
            if parts.len() >= 4 {
                info.width = parts[2].parse::<u32>().ok().filter(|&w| w > 0);
                info.height = parts[3].parse::<u32>().ok().filter(|&h| h > 0);
            }
        } else if codec_type == "audio" && info.audio_codec.is_none() {
            if !codec_name.is_empty() && codec_name != "N/A" {
                info.audio_codec = Some(codec_name.to_ascii_lowercase());
            }
        }
    }
    info
}

/// Resolves and caches the direct YouTube best-video URL per video ID for 3 hours.
pub fn resolve_cached_stream_url(
    source_url: &str,
    need_audio_url: bool,
    force_refresh: bool,
) -> Result<CachedStreamEntry, String> {
    let key = stream_cache_key(source_url);
    let key_lock = stream_cache().key_lock(&key);
    let _guard = key_lock.lock().unwrap_or_else(|e| e.into_inner());

    if !force_refresh {
        if let Some(mut entry) = stream_cache().get_fresh(&key, STREAM_URL_TTL) {
            if !need_audio_url || entry.audio_url.is_some() || entry.probe.audio_codec.is_some() {
                let age_mins = entry.resolved_at.elapsed().as_secs() / 60;
                AppLogger::info_keyed(
                    format!("stream_cache_hit_{}", key),
                    format!(
                        "Reusing cached stream URL for {} (age: {}m, skipping yt-dlp).",
                        key, age_mins
                    ),
                );
                return Ok(entry);
            }
            if let Ok(a_url) = run_ytdlp_get_url(source_url, BEST_AUDIO_FORMAT_SPEC) {
                entry.audio_url = Some(a_url);
                stream_cache().insert(key, entry.clone());
                return Ok(entry);
            }
        }
    } else {
        stream_cache().invalidate(&key);
    }

    let video_url = run_ytdlp_get_url(source_url, BEST_VIDEO_FORMAT_SPEC)?;
    let probe = probe_media_streams(&video_url);
    let audio_url = if need_audio_url && probe.audio_codec.is_none() {
        run_ytdlp_get_url(source_url, BEST_AUDIO_FORMAT_SPEC).ok()
    } else {
        None
    };

    let entry = CachedStreamEntry {
        video_url,
        audio_url,
        probe: probe.clone(),
        resolved_at: Instant::now(),
    };
    stream_cache().insert(key.clone(), entry.clone());

    AppLogger::info(format!(
        "Cached direct stream URL for {} (codec: {}, {}x{}, TTL: 3h).",
        key,
        probe.video_codec.as_deref().unwrap_or("unknown"),
        probe.width.unwrap_or(0),
        probe.height.unwrap_or(0)
    ));
    Ok(entry)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuBackend {
    NvidiaNvenc,
    AmdAmf,
}

impl GpuBackend {
    pub fn encoder_name(self) -> &'static str {
        match self {
            GpuBackend::NvidiaNvenc => "h264_nvenc",
            GpuBackend::AmdAmf => "h264_amf",
        }
    }

    pub fn encoder_args(self) -> &'static [&'static str] {
        match self {
            GpuBackend::NvidiaNvenc => &["-preset", "p4", "-cq", "19"],
            GpuBackend::AmdAmf => &[
                "-quality", "balanced", "-rc", "cqp", "-qp_i", "19", "-qp_p", "19",
            ],
        }
    }
}

/// Selects the active GPU hardware encoder (`h264_nvenc` or `h264_amf`) with zero CPU fallback.
pub fn select_gpu_backend() -> Result<GpuBackend, String> {
    let gpu = probe_gpu_status();
    let encoders = probe_ffmpeg_hw_encoders();
    match gpu.vendor {
        GpuVendor::Nvidia => {
            if encoders.nvenc {
                Ok(GpuBackend::NvidiaNvenc)
            } else {
                Err("NVIDIA GPU detected, but FFmpeg lacks 'h264_nvenc' encoder support. CPU fallback is disabled.".to_string())
            }
        }
        GpuVendor::Amd => {
            if encoders.amf {
                Ok(GpuBackend::AmdAmf)
            } else {
                Err("AMD GPU detected, but FFmpeg lacks 'h264_amf' encoder support. CPU fallback is disabled.".to_string())
            }
        }
        GpuVendor::Cpu => {
            if encoders.nvenc {
                Ok(GpuBackend::NvidiaNvenc)
            } else if encoders.amf {
                Ok(GpuBackend::AmdAmf)
            } else {
                Err("No supported GPU (NVIDIA NVENC or AMD AMF) detected for hardware-only clip export. CPU encoding is disabled.".to_string())
            }
        }
    }
}

pub fn cuvid_decoder_for_codec(codec_name: &str) -> Option<&'static str> {
    match codec_name.trim().to_ascii_lowercase().as_str() {
        "h264" | "avc1" => Some("h264_cuvid"),
        "vp9" => Some("vp9_cuvid"),
        "av1" | "av01" => Some("av1_cuvid"),
        "hevc" | "h265" | "hev1" | "hvc1" => Some("hevc_cuvid"),
        "vp8" => Some("vp8_cuvid"),
        _ => None,
    }
}

/// Computes even pixel crop margins `(top, bottom, left, right)` for CUVID `-crop`.
pub fn compute_cuvid_crop(width: u32, height: u32, aspect: ClipAspectRatio) -> Option<(u32, u32, u32, u32)> {
    if width < 16 || height < 16 {
        return None;
    }
    let w_even = width & !1;
    let h_even = height & !1;

    match aspect {
        ClipAspectRatio::Portrait9x16 => {
            if (w_even as u64) * 16 > (h_even as u64) * 9 {
                let target_w = (((h_even as f64 * 9.0 / 16.0).round() as u32) & !1).clamp(2, w_even);
                let left = ((w_even - target_w) / 2) & !1;
                let right = (width - target_w).saturating_sub(left);
                Some((0, 0, left, right))
            } else {
                let target_h = (((w_even as f64 * 16.0 / 9.0).round() as u32) & !1).clamp(2, h_even);
                let top = ((h_even - target_h) / 2) & !1;
                let bottom = (height - target_h).saturating_sub(top);
                Some((top, bottom, 0, 0))
            }
        }
        ClipAspectRatio::Square1x1 => {
            let side = w_even.min(h_even).max(2);
            let left = ((w_even - side) / 2) & !1;
            let right = (width - side).saturating_sub(left);
            let top = ((h_even - side) / 2) & !1;
            let bottom = (height - side).saturating_sub(top);
            Some((top, bottom, left, right))
        }
        ClipAspectRatio::Landscape16x9 | ClipAspectRatio::Portrait9x16Cam => None,
    }
}

/// Builds a Vulkan `libplacebo` GPU-only video filtergraph (`format=vulkan` enforced at input).
pub fn build_vulkan_libplacebo_filter(
    aspect: ClipAspectRatio,
    webcam_pos: WebcamPosition,
    webcam_crop: Option<WebcamCropRect>,
) -> String {
    match aspect {
        ClipAspectRatio::Portrait9x16 => {
            "[0:v]format=vulkan,libplacebo=w=1080:h=1920:crop_w='min(iw,ih*9/16)':crop_h='min(ih,iw*16/9)':crop_x='(iw-cw)/2':crop_y='(ih-ch)/2':reset_sar=1:format=yuv420p[v]"
                .to_string()
        }
        ClipAspectRatio::Square1x1 => {
            "[0:v]format=vulkan,libplacebo=w=1080:h=1080:crop_w='min(iw,ih)':crop_h='min(iw,ih)':crop_x='(iw-cw)/2':crop_y='(ih-ch)/2':reset_sar=1:format=yuv420p[v]"
                .to_string()
        }
        ClipAspectRatio::Landscape16x9 => {
            "[0:v]format=vulkan,libplacebo=w='trunc(iw/2)*2':h='trunc(ih/2)*2':reset_sar=1:format=yuv420p[v]"
                .to_string()
        }
        ClipAspectRatio::Portrait9x16Cam => {
            let (cam_w, cam_h, cam_x, cam_y, cam_out_h) = if let Some(raw_crop) = webcam_crop {
                let c = sanitize_webcam_crop(raw_crop);
                let out_h = c.cam_out_h.unwrap_or(840).clamp(240, 1120) & !1;
                let target_ar = 1080.0 / out_h as f64;
                // Center-crop inside user's free-form box to match 1080:cam_out_h with zero stretching
                let cw_expr = format!(
                    "max(2,min(iw*{w:.6},ih*{h:.6}*{ar:.6}))",
                    w = c.w,
                    h = c.h,
                    ar = target_ar
                );
                let ch_expr = format!(
                    "max(2,min(ih*{h:.6},iw*{w:.6}/{ar:.6}))",
                    h = c.h,
                    w = c.w,
                    ar = target_ar
                );
                let cx_expr = format!("iw*{x:.6}+(iw*{w:.6}-cw)/2", x = c.x, w = c.w);
                let cy_expr = format!("ih*{y:.6}+(ih*{h:.6}-ch)/2", y = c.y, h = c.h);
                (cw_expr, ch_expr, cx_expr, cy_expr, out_h)
            } else {
                let cy = match webcam_pos {
                    WebcamPosition::TopLeft => "0",
                    WebcamPosition::MidLeft => "(ih-ch)/2",
                    WebcamPosition::BottomLeft => "ih-ch",
                };
                (
                    "min(iw*0.28,ih*0.48)".to_string(),
                    "min(iw*0.28,ih*0.48)*7/9".to_string(),
                    "0".to_string(),
                    cy.to_string(),
                    840,
                )
            };
            let game_out_h = 1920u32.saturating_sub(cam_out_h);

            format!(
                "[0:v]format=vulkan,split=2[v_cam][v_game];\
                 [v_cam]libplacebo=w=1080:h=1920:crop_w='{cw}':crop_h='{ch}':crop_x='{cx}':crop_y='{cy}':pos_x=0:pos_y=0:pos_w=1080:pos_h={cam_out_h}:fillcolor=black@0:format=rgba:reset_sar=1[cam_pad];\
                 [v_game]libplacebo=w=1080:h=1920:crop_w='min(iw,ih*1080/{game_out_h})':crop_h='min(ih,iw*{game_out_h}/1080)':crop_x='(iw-cw)/2':crop_y='(ih-ch)/2':pos_x=0:pos_y={cam_out_h}:pos_w=1080:pos_h={game_out_h}:fillcolor=black@0:format=rgba:reset_sar=1[game_pad];\
                 [cam_pad][game_pad]libplacebo=inputs=2:w=1080:h=1920:reset_sar=1:format=yuv420p[v]",
                cw = cam_w,
                ch = cam_h,
                cx = cam_x,
                cy = cam_y,
                cam_out_h = cam_out_h,
                game_out_h = game_out_h
            )
        }
    }
}

/// Builds CUDA-only filtergraph (`scale_cuda` in VRAM) for NVIDIA `16:9`, `9:16`, and `1:1`.
pub fn build_cuda_scale_filter(aspect: ClipAspectRatio) -> Option<String> {
    match aspect {
        ClipAspectRatio::Landscape16x9 => Some(
            "[0:v]scale_cuda=w=trunc(iw/2)*2:h=trunc(ih/2)*2:passthrough=1:format=nv12,setsar=1[v]"
                .to_string(),
        ),
        ClipAspectRatio::Portrait9x16 => Some(
            "[0:v]scale_cuda=w=1080:h=1920:interp_algo=lanczos:reset_sar=1:format=nv12,setsar=1[v]"
                .to_string(),
        ),
        ClipAspectRatio::Square1x1 => Some(
            "[0:v]scale_cuda=w=1080:h=1080:interp_algo=lanczos:reset_sar=1:format=nv12,setsar=1[v]"
                .to_string(),
        ),
        ClipAspectRatio::Portrait9x16Cam => None,
    }
}

fn build_audio_only_gpu_filter(aspect: ClipAspectRatio, backend: GpuBackend) -> String {
    let (w, h, wave_y) = match aspect {
        ClipAspectRatio::Portrait9x16 | ClipAspectRatio::Portrait9x16Cam => (1080, 1920, 860),
        ClipAspectRatio::Square1x1 => (1080, 1080, 440),
        ClipAspectRatio::Landscape16x9 => (1920, 1080, 440),
    };
    match backend {
        GpuBackend::NvidiaNvenc => format!(
            "[0:a]showwaves=s=900x200:mode=cline:rate=30:colors=#6366F1|#EC4899[wave];\
             color=c=#07070B:s={w}x{h}:r=30[bg];\
             [bg][wave]overlay=(W-w)/2:{wave_y}:shortest=1,format=nv12,hwupload_cuda[v]"
        ),
        GpuBackend::AmdAmf => format!(
            "[0:a]showwaves=s=900x200:mode=cline:rate=30:colors=#6366F1|#EC4899[wave];\
             color=c=#07070B:s={w}x{h}:r=30[bg];\
             [bg][wave]overlay=(W-w)/2:{wave_y}:shortest=1,format=yuv420p[v]"
        ),
    }
}

/// Determines whether audio from `path_or_url` can be stream-copied (`-c:a copy`) into MP4.
pub fn can_stream_copy_audio_to_mp4(path_or_url: &str, probed_codec: Option<&str>) -> bool {
    if let Some(codec) = probed_codec {
        let c = codec.trim().to_ascii_lowercase();
        if matches!(c.as_str(), "aac" | "mp3" | "alac" | "ac3" | "eac3") {
            return true;
        }
        if matches!(c.as_str(), "opus" | "vorbis" | "flac") || c.starts_with("pcm_") {
            return false;
        }
    }
    let clean = path_or_url.split('?').next().unwrap_or(path_or_url);
    let ext = Path::new(clean)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "m4a" | "aac" | "mp3" | "mp4" | "m4v" | "mov")
}

/// Parses FFmpeg `time=HH:MM:SS.xx` against clip duration for smooth `0-100%` progress.
pub fn parse_ffmpeg_export_progress(line: &str, expected_duration_secs: f64) -> Option<(f32, Option<String>)> {
    let time_idx = line.find("time=")?;
    let time_raw = line[time_idx + 5..].trim_start().split_whitespace().next()?;
    if time_raw.eq_ignore_ascii_case("N/A") || time_raw.starts_with('-') {
        return None;
    }
    let parts: Vec<&str> = time_raw.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let hrs: f64 = parts[0].parse().ok()?;
    let mins: f64 = parts[1].parse().ok()?;
    let secs: f64 = parts[2].parse().ok()?;
    let current_secs = hrs * 3600.0 + mins * 60.0 + secs;
    if !current_secs.is_finite() || current_secs < 0.0 {
        return None;
    }
    let pct = if expected_duration_secs > 0.05 {
        ((current_secs / expected_duration_secs) * 100.0).clamp(0.0, 99.5) as f32
    } else {
        0.0
    };

    let speed = line.find("speed=").and_then(|idx| {
        let s = line[idx + 6..].trim_start().split_whitespace().next()?;
        if s.eq_ignore_ascii_case("N/A") {
            None
        } else {
            Some(s.to_string())
        }
    });

    Some((pct, speed))
}

fn read_crlf_chunks<R: Read, F: FnMut(&str)>(mut reader: R, mut on_line: F) {
    let mut buf = [0u8; 2048];
    let mut pending = Vec::new();
    while let Ok(n) = reader.read(&mut buf) {
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if b == b'\n' || b == b'\r' {
                if !pending.is_empty() {
                    let s = String::from_utf8_lossy(&pending);
                    on_line(&s);
                    pending.clear();
                }
            } else {
                pending.push(b);
            }
        }
    }
    if !pending.is_empty() {
        let s = String::from_utf8_lossy(&pending);
        on_line(&s);
    }
}

fn is_http_auth_expired(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("403 forbidden")
        || lower.contains("http error 403")
        || lower.contains("410 gone")
        || lower.contains("http error 410")
        || lower.contains("server returned 403")
        || lower.contains("server returned 410")
}

fn is_gpu_pipeline_error(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("nvenc")
        || lower.contains("cuvid")
        || lower.contains("cuda")
        || lower.contains("h264_amf")
        || lower.contains("amf")
        || lower.contains("d3d11")
        || lower.contains("vulkan")
        || lower.contains("libplacebo")
        || lower.contains("no capable devices")
        || lower.contains("impossible to convert")
        || lower.contains("automatic conversion is disabled")
        || lower.contains("error initializing output stream")
        || lower.contains("error while opening encoder")
}

fn is_network_stream_seek_failure(stderr: &str) -> bool {
    if is_gpu_pipeline_error(stderr) {
        return false;
    }
    let lower = stderr.to_ascii_lowercase();
    lower.contains("server returned")
        || lower.contains("http error")
        || lower.contains("connection reset")
        || lower.contains("connection refused")
        || lower.contains("operation timed out")
        || lower.contains("timed out")
        || lower.contains("end of file")
        || lower.contains("invalid data found")
        || lower.contains("moov atom not found")
        || lower.contains("could not seek")
        || lower.contains("seek failed")
        || lower.contains("hls")
        || lower.contains("404 not found")
        || lower.contains("503 service")
}

/// Extracts a single JPEG video frame screenshot at `start_sec` for interactive webcam crop placement.
pub fn extract_clip_frame_preview(
    video_path: Option<&Path>,
    source_url: Option<&str>,
    start_sec: f64,
) -> Result<ClipFramePreview, String> {
    let target_sec = if start_sec.is_finite() {
        start_sec.max(0.0)
    } else {
        0.0
    };

    let cached_url_ref: Option<String>;
    let input_spec: String = if let Some(vp) = video_path.filter(|p| p.exists()) {
        cached_url_ref = None;
        vp.to_string_lossy().to_string()
    } else if let Some(url) = source_url.filter(|u| is_http_url(u)) {
        cached_url_ref = Some(url.to_string());
        resolve_cached_stream_url(url, false, false)?.video_url
    } else {
        return Err("No video file or YouTube URL loaded to capture a preview frame.".to_string());
    };

    let run_extract = |spec: &str, out_jpg: &Path| -> Result<Vec<u8>, String> {
        let mut cmd = ffmpeg_command();
        cmd.arg("-y");
        if is_http_url(spec) {
            cmd.args([
                "-reconnect",
                "1",
                "-reconnect_streamed",
                "1",
                "-reconnect_delay_max",
                "5",
            ]);
        }
        cmd.args([
            "-ss",
            &format!("{:.3}", target_sec),
            "-i",
            spec,
            "-frames:v",
            "1",
            "-q:v",
            "2",
        ])
        .arg(out_jpg)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
        apply_low_priority_no_window(&mut cmd);

        let out = cmd
            .output()
            .map_err(|e| format!("Failed to invoke FFmpeg for frame screenshot: {}", e))?;

        if !out.status.success() || !out_jpg.exists() {
            let _ = std::fs::remove_file(out_jpg);
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(err.trim().to_string());
        }

        let bytes = std::fs::read(out_jpg)
            .map_err(|e| format!("Failed to read extracted frame image: {}", e));
        let _ = std::fs::remove_file(out_jpg);
        bytes
    };

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = TEMP_CLIP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_jpg = std::env::temp_dir().join(format!(
        "aiclip_frame_{}_{}_{}.jpg",
        std::process::id(),
        nonce,
        seq
    ));

    let bytes = match run_extract(&input_spec, &temp_jpg) {
        Ok(b) => b,
        Err(err) => {
            if let Some(ref url) = cached_url_ref {
                if is_http_auth_expired(&err) {
                    AppLogger::info("Cached stream URL expired (HTTP 403/410) during frame preview; refreshing...");
                    let refreshed = resolve_cached_stream_url(url, false, true)?;
                    run_extract(&refreshed.video_url, &temp_jpg).map_err(|e2| {
                        format!("FFmpeg could not extract video frame after URL refresh: {}", e2)
                    })?
                } else {
                    return Err(format!("FFmpeg could not extract video frame: {}", err));
                }
            } else {
                return Err(format!("FFmpeg could not extract video frame: {}", err));
            }
        }
    };

    let (width, height) = parse_jpeg_dimensions(&bytes).unwrap_or((1920, 1080));
    let b64 = encode_base64(&bytes);

    Ok(ClipFramePreview {
        data_url: format!("data:image/jpeg;base64,{}", b64),
        width,
        height,
    })
}

/// Stream-copy network fallback (ONLY used if direct HTTP stream seeking fails on livestream/HLS).
/// Uses `yt-dlp --download-sections` padded by 5s with pure stream copy (NO `--force-keyframes-at-cuts`, NO `libx264`).
fn download_youtube_range_stream_copy(
    url: &str,
    start_sec: f64,
    end_sec: f64,
    has_local_audio: bool,
    temp_dir: &Path,
    on_download: Option<&Arc<dyn Fn(YtdlpProgressUpdate) + Send + Sync>>,
) -> Result<(PathBuf, f64), String> {
    let pad_start = (start_sec - 5.0).max(0.0);
    let pad_end = end_sec + 5.0;
    let expected_dur = (pad_end - pad_start).max(1.0);
    let section_spec = format!("*{}-{}", format_hms(pad_start), format_hms(pad_end));
    let section_template = temp_dir.join("yt_clip_slice.%(ext)s");
    let format_spec = if has_local_audio {
        BEST_VIDEO_FORMAT_SPEC
    } else {
        "bestvideo[vcodec^=av01]/bestvideo[vcodec^=vp9]+bestaudio/bestvideo+bestaudio/best"
    };

    AppLogger::warn(format!(
        "Direct HTTP stream seeking failed; falling back to stream-copy section download {} (padded ±5s, zero re-encode)...",
        section_spec
    ));

    if let Some(cb) = on_download {
        cb(YtdlpProgressUpdate {
            status: DownloadStatus::Downloading,
            progress: 0.0,
            downloaded_bytes: None,
            total_bytes: None,
            speed: None,
            eta: None,
            message: format!("Stream-copy fallback {}...", section_spec),
        });
    }

    let (mut cmd, _) = ytdlp_command();
    cmd.args(YTDLP_PROGRESS_ARGS);
    cmd.args([
        "-f",
        format_spec,
        "--download-sections",
        &section_spec,
        "--no-playlist",
        "--no-warnings",
        "--concurrent-fragments",
        "8",
        "--retries",
        "3",
        "--fragment-retries",
        "3",
        "-o",
    ])
    .arg(&section_template)
    .arg(url);

    let cb_clone = on_download.cloned();
    let out = match run_ytdlp_streaming(
        cmd,
        None,
        "Failed to invoke yt-dlp for stream-copy slice fallback",
        "Finalizing stream-copy slice...",
        expected_dur,
        move |update| {
            if let Some(cb) = &cb_clone {
                cb(update);
            }
        },
    ) {
        Ok(o) => o,
        Err(e) => {
            if let Some(cb) = on_download {
                cb(YtdlpProgressUpdate {
                    status: DownloadStatus::Error,
                    progress: 0.0,
                    downloaded_bytes: None,
                    total_bytes: None,
                    speed: None,
                    eta: None,
                    message: e.clone(),
                });
            }
            return Err(e);
        }
    };

    let resolved_out = std::fs::read_dir(temp_dir).ok().and_then(|rd| {
        rd.flatten().map(|e| e.path()).find(|p| {
            p.is_file()
                && !matches!(
                    p.extension().and_then(|e| e.to_str()),
                    Some("part") | Some("ytdl")
                )
        })
    });

    if out.status.success() {
        if let Some(section_out) = resolved_out {
            return Ok((section_out, pad_start));
        }
    }

    let err = String::from_utf8_lossy(&out.stderr).to_string();
    let full_err = format!(
        "yt-dlp stream-copy fallback failed for {}: {}",
        section_spec,
        err.trim()
    );
    if let Some(cb) = on_download {
        cb(YtdlpProgressUpdate {
            status: DownloadStatus::Error,
            progress: 0.0,
            downloaded_bytes: None,
            total_bytes: None,
            speed: None,
            eta: None,
            message: full_err.clone(),
        });
    }
    Err(full_err)
}

#[derive(Debug, Clone)]
enum GpuMode {
    CudaDirect,
    CudaCuvidCrop {
        decoder: &'static str,
        crop_arg: String,
        filter_complex: String,
    },
    VulkanPlacebo {
        filter_complex: String,
    },
    D3d11Direct,
    AudioOnlyGpu {
        filter_complex: String,
    },
}

fn plan_gpu_pipeline(
    backend: GpuBackend,
    aspect: ClipAspectRatio,
    webcam_pos: WebcamPosition,
    webcam_crop: Option<WebcamCropRect>,
    probe: &StreamProbeInfo,
    is_audio_only: bool,
) -> GpuMode {
    if is_audio_only {
        return GpuMode::AudioOnlyGpu {
            filter_complex: build_audio_only_gpu_filter(aspect, backend),
        };
    }

    match (backend, aspect) {
        (GpuBackend::NvidiaNvenc, ClipAspectRatio::Landscape16x9) => GpuMode::CudaDirect,
        (GpuBackend::AmdAmf, ClipAspectRatio::Landscape16x9) => GpuMode::D3d11Direct,
        (GpuBackend::NvidiaNvenc, ClipAspectRatio::Portrait9x16 | ClipAspectRatio::Square1x1) => {
            if let (Some(codec), Some(w), Some(h)) =
                (&probe.video_codec, probe.width, probe.height)
            {
                if let (Some(decoder), Some((top, bottom, left, right))) = (
                    cuvid_decoder_for_codec(codec),
                    compute_cuvid_crop(w, h, aspect),
                ) {
                    if let Some(filter_complex) = build_cuda_scale_filter(aspect) {
                        return GpuMode::CudaCuvidCrop {
                            decoder,
                            crop_arg: format!("{}x{}x{}x{}", top, bottom, left, right),
                            filter_complex,
                        };
                    }
                }
            }
            GpuMode::VulkanPlacebo {
                filter_complex: build_vulkan_libplacebo_filter(aspect, webcam_pos, webcam_crop),
            }
        }
        (_, _) => GpuMode::VulkanPlacebo {
            filter_complex: build_vulkan_libplacebo_filter(aspect, webcam_pos, webcam_crop),
        },
    }
}

struct AudioSourceSpec {
    input_spec: String,
    seek_sec: f64,
    stream_copy: bool,
}

#[allow(clippy::too_many_arguments)]
fn run_ffmpeg_gpu_pass(
    backend: GpuBackend,
    mode: &GpuMode,
    video_input: &str,
    video_seek_sec: f64,
    duration: f64,
    separate_audio: Option<&AudioSourceSpec>,
    video_has_copyable_audio: bool,
    output_mp4: &Path,
    on_download: Option<&Arc<dyn Fn(YtdlpProgressUpdate) + Send + Sync>>,
) -> Result<(), String> {
    let mut cmd = ffmpeg_command();
    cmd.args(["-y", "-noauto_conversion_filters"]);

    match mode {
        GpuMode::CudaDirect => {
            cmd.args(["-hwaccel", "cuda", "-hwaccel_output_format", "cuda"]);
        }
        GpuMode::CudaCuvidCrop {
            decoder, crop_arg, ..
        } => {
            cmd.args([
                "-hwaccel",
                "cuda",
                "-hwaccel_output_format",
                "cuda",
                "-c:v",
                decoder,
                "-crop",
                crop_arg,
            ]);
        }
        GpuMode::VulkanPlacebo { .. } => {
            cmd.args([
                "-init_hw_device",
                "vulkan=vk",
                "-hwaccel",
                "vulkan",
                "-hwaccel_output_format",
                "vulkan",
                "-filter_hw_device",
                "vk",
            ]);
        }
        GpuMode::D3d11Direct => {
            cmd.args(["-hwaccel", "d3d11va", "-hwaccel_output_format", "d3d11"]);
        }
        GpuMode::AudioOnlyGpu { .. } => {
            if matches!(backend, GpuBackend::NvidiaNvenc) {
                cmd.args(["-init_hw_device", "cuda=cu", "-filter_hw_device", "cu"]);
            }
        }
    }

    if is_http_url(video_input) {
        cmd.args([
            "-reconnect",
            "1",
            "-reconnect_streamed",
            "1",
            "-reconnect_delay_max",
            "5",
        ]);
    }
    cmd.args([
        "-ss",
        &format!("{:.3}", video_seek_sec),
        "-t",
        &format!("{:.3}", duration),
        "-i",
        video_input,
    ]);

    if let Some(audio) = separate_audio {
        if is_http_url(&audio.input_spec) {
            cmd.args([
                "-reconnect",
                "1",
                "-reconnect_streamed",
                "1",
                "-reconnect_delay_max",
                "5",
            ]);
        }
        cmd.args([
            "-ss",
            &format!("{:.3}", audio.seek_sec),
            "-t",
            &format!("{:.3}", duration),
            "-i",
            &audio.input_spec,
        ]);
    }

    match mode {
        GpuMode::CudaDirect => {
            let fg = build_cuda_scale_filter(ClipAspectRatio::Landscape16x9).unwrap();
            cmd.args(["-filter_complex", &fg, "-map", "[v]"]);
        }
        GpuMode::D3d11Direct => {
            cmd.args(["-map", "0:v"]);
        }
        GpuMode::CudaCuvidCrop { filter_complex, .. }
        | GpuMode::VulkanPlacebo { filter_complex }
        | GpuMode::AudioOnlyGpu { filter_complex } => {
            cmd.args(["-filter_complex", filter_complex, "-map", "[v]"]);
        }
    }

    let (audio_map, use_audio_copy) = if let Some(audio) = separate_audio {
        ("1:a?", audio.stream_copy)
    } else {
        ("0:a?", video_has_copyable_audio)
    };
    cmd.args(["-map", audio_map, "-c:v", backend.encoder_name()]);
    cmd.args(backend.encoder_args());

    if use_audio_copy {
        cmd.args(["-c:a", "copy"]);
    } else {
        cmd.args(["-c:a", "aac", "-b:a", "192k"]);
    }

    cmd.args(["-movflags", "+faststart", "-shortest"])
        .arg(output_mp4);

    let mode_lbl = match mode {
        GpuMode::CudaDirect => "CUDA VRAM 16:9",
        GpuMode::CudaCuvidCrop { decoder, .. } => decoder,
        GpuMode::VulkanPlacebo { .. } => "Vulkan libplacebo",
        GpuMode::D3d11Direct => "D3D11VA 16:9",
        GpuMode::AudioOnlyGpu { .. } => "GPU Waveform",
    };
    AppLogger::emit_cmd_line(
        "CMD",
        "info",
        format!(
            "ffmpeg [{} -> {} | audio: {}] -ss {:.3} -t {:.3} -> \"{}\"",
            mode_lbl,
            backend.encoder_name(),
            if use_audio_copy { "copy" } else { "aac" },
            video_seek_sec,
            duration,
            output_mp4.display()
        ),
    );

    cmd.stdout(Stdio::null()).stderr(Stdio::piped());
    apply_low_priority_no_window(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to launch FFmpeg GPU clip export: {}", e))?;
    let stderr_pipe = child.stderr.take();
    let cb_clone = on_download.cloned();
    let max_pct_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));

    let err_handle = thread::spawn(move || {
        let mut collected = String::new();
        if let Some(pipe) = stderr_pipe {
            read_crlf_chunks(pipe, |line| {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    return;
                }
                AppLogger::emit_cmd_line("FFMPEG", "stderr", trimmed);
                if !collected.is_empty() {
                    collected.push('\n');
                }
                collected.push_str(trimmed);

                if let Some((pct, speed)) = parse_ffmpeg_export_progress(trimmed, duration) {
                    let prev = f32::from_bits(max_pct_bits.load(Ordering::Relaxed));
                    let monotonic = prev.max(pct);
                    max_pct_bits.store(monotonic.to_bits(), Ordering::Relaxed);
                    if let Some(cb) = &cb_clone {
                        cb(YtdlpProgressUpdate {
                            status: DownloadStatus::Processing,
                            progress: monotonic,
                            downloaded_bytes: None,
                            total_bytes: None,
                            speed,
                            eta: None,
                            message: format!("GPU encoding {:.0}%...", monotonic),
                        });
                    }
                }
            });
        }
        collected
    });

    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for FFmpeg GPU clip export: {}", e))?;
    let stderr_text = err_handle.join().unwrap_or_default();

    if status.success() && output_mp4.exists() {
        let file_len = std::fs::metadata(output_mp4).map(|m| m.len()).unwrap_or(0);
        if file_len > 0 {
            return Ok(());
        }
    }

    let _ = std::fs::remove_file(output_mp4);
    Err(stderr_text)
}

/// Exports a clean, raw trimmed clip using a 100% GPU-only single-pass pipeline
/// (`h264_nvenc` on NVIDIA, `h264_amf` on AMD) with zero CPU video processing and zero CPU fallback.
#[allow(clippy::too_many_arguments)]
pub fn export_clip_video(
    video_path: Option<&Path>,
    audio_path: Option<&Path>,
    source_url: Option<&str>,
    start_sec: f64,
    end_sec: f64,
    aspect: ClipAspectRatio,
    webcam_pos: WebcamPosition,
    webcam_crop: Option<WebcamCropRect>,
    output_mp4: &Path,
    on_download: Option<Arc<dyn Fn(YtdlpProgressUpdate) + Send + Sync>>,
) -> Result<(), String> {
    if !start_sec.is_finite() || !end_sec.is_finite() || end_sec <= start_sec + 0.5 {
        return Err("Clip end time must be greater than start time.".to_string());
    }

    let backend = match select_gpu_backend() {
        Ok(b) => b,
        Err(e) => {
            AppLogger::error("GPU clip export aborted: no GPU hardware encoder available.", Some(e.clone()));
            if let Some(cb) = &on_download {
                cb(YtdlpProgressUpdate {
                    status: DownloadStatus::Error,
                    progress: 0.0,
                    downloaded_bytes: None,
                    total_bytes: None,
                    speed: None,
                    eta: None,
                    message: e.clone(),
                });
            }
            return Err(e);
        }
    };

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = TEMP_CLIP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_dir = std::env::temp_dir().join(format!(
        "aiclip_clip_{}_{}_{}",
        std::process::id(),
        nonce,
        seq
    ));
    std::fs::create_dir_all(&temp_dir)
        .map_err(|e| format!("Failed to create temp clip directory: {}", e))?;

    let result = export_clip_video_inner(
        backend,
        &temp_dir,
        video_path,
        audio_path,
        source_url,
        start_sec,
        end_sec,
        aspect,
        webcam_pos,
        webcam_crop,
        output_mp4,
        on_download.as_ref(),
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
    result
}

#[allow(clippy::too_many_arguments)]
fn export_clip_video_inner(
    backend: GpuBackend,
    temp_dir: &Path,
    video_path: Option<&Path>,
    audio_path: Option<&Path>,
    source_url: Option<&str>,
    start_sec: f64,
    end_sec: f64,
    aspect: ClipAspectRatio,
    webcam_pos: WebcamPosition,
    webcam_crop: Option<WebcamCropRect>,
    output_mp4: &Path,
    on_download: Option<&Arc<dyn Fn(YtdlpProgressUpdate) + Send + Sync>>,
) -> Result<(), String> {
    let export_start = Instant::now();
    let duration = (end_sec - start_sec).max(0.5);

    let local_audio = audio_path.filter(|p| p.exists() && p.is_file());
    let local_audio_spec = local_audio.map(|ap| {
        let ap_str = ap.to_string_lossy().to_string();
        let copy_ok = can_stream_copy_audio_to_mp4(&ap_str, None);
        AudioSourceSpec {
            input_spec: ap_str,
            seek_sec: start_sec.max(0.0),
            stream_copy: copy_ok,
        }
    });

    let emit_progress_start = |msg: &str| {
        if let Some(cb) = on_download {
            cb(YtdlpProgressUpdate {
                status: DownloadStatus::Processing,
                progress: 0.0,
                downloaded_bytes: None,
                total_bytes: None,
                speed: None,
                eta: None,
                message: msg.to_string(),
            });
        }
    };

    let finish_ok = |mode_used: &GpuMode| {
        let elapsed = export_start.elapsed().as_secs_f64();
        let file_size = std::fs::metadata(output_mp4).map(|m| m.len()).ok();
        let ratio_lbl = match aspect {
            ClipAspectRatio::Portrait9x16 => "9:16",
            ClipAspectRatio::Portrait9x16Cam => "9:16 with Cam",
            ClipAspectRatio::Square1x1 => "1:1",
            ClipAspectRatio::Landscape16x9 => "16:9",
        };
        let pipeline_lbl = match mode_used {
            GpuMode::CudaDirect => "CUDA VRAM",
            GpuMode::CudaCuvidCrop { decoder, .. } => decoder,
            GpuMode::VulkanPlacebo { .. } => "Vulkan libplacebo",
            GpuMode::D3d11Direct => "D3D11VA",
            GpuMode::AudioOnlyGpu { .. } => "GPU Waveform",
        };
        AppLogger::info(format!(
            "Exported {} clip via {} ({}) in {:.2}s: {}",
            ratio_lbl,
            backend.encoder_name(),
            pipeline_lbl,
            elapsed,
            output_mp4.display()
        ));
        if let Some(cb) = on_download {
            cb(YtdlpProgressUpdate {
                status: DownloadStatus::Completed,
                progress: 100.0,
                downloaded_bytes: file_size,
                total_bytes: file_size,
                speed: None,
                eta: None,
                message: format!("Exported in {:.2}s", elapsed),
            });
        }
    };

    let abort_gpu_error = |err_text: String| -> String {
        let full_msg = format!(
            "GPU clip export failed ({}): {}",
            backend.encoder_name(),
            err_text.lines().last().unwrap_or(err_text.trim())
        );
        AppLogger::error(full_msg.clone(), Some(err_text.clone()));
        if let Some(cb) = on_download {
            cb(YtdlpProgressUpdate {
                status: DownloadStatus::Error,
                progress: 0.0,
                downloaded_bytes: None,
                total_bytes: None,
                speed: None,
                eta: None,
                message: full_msg.clone(),
            });
        }
        format!("FFmpeg GPU export failed: {}", err_text)
    };

    // Path A: Local video file
    if let Some(vp) = video_path.filter(|p| p.exists()) {
        let vp_str = vp.to_string_lossy().to_string();
        let probe = probe_media_streams(&vp_str);
        let use_separate_audio = if probe.audio_codec.is_some() {
            None
        } else {
            local_audio_spec.as_ref()
        };
        let video_audio_copy = can_stream_copy_audio_to_mp4(&vp_str, probe.audio_codec.as_deref());
        let mode = plan_gpu_pipeline(backend, aspect, webcam_pos, webcam_crop, &probe, false);

        emit_progress_start("Starting GPU export...");
        return match run_ffmpeg_gpu_pass(
            backend,
            &mode,
            &vp_str,
            start_sec.max(0.0),
            duration,
            use_separate_audio,
            video_audio_copy,
            output_mp4,
            on_download,
        ) {
            Ok(()) => {
                finish_ok(&mode);
                Ok(())
            }
            Err(err) => Err(abort_gpu_error(err)),
        };
    }

    // Path B: Single-pass HTTP URL + local library audio (zero temp yt_clip_src.mp4)
    if let Some(url) = source_url.filter(|u| is_http_url(u)) {
        emit_progress_start("Resolving cached stream URL...");
        let need_remote_audio = local_audio_spec.is_none();
        let mut entry = resolve_cached_stream_url(url, need_remote_audio, false)?;

        let build_audio_spec = |e: &CachedStreamEntry| -> Option<AudioSourceSpec> {
            if let Some(ref local) = local_audio_spec {
                Some(AudioSourceSpec {
                    input_spec: local.input_spec.clone(),
                    seek_sec: local.seek_sec,
                    stream_copy: local.stream_copy,
                })
            } else {
                e.audio_url.as_ref().map(|a_url| AudioSourceSpec {
                    input_spec: a_url.clone(),
                    seek_sec: start_sec.max(0.0),
                    stream_copy: can_stream_copy_audio_to_mp4(a_url, None),
                })
            }
        };

        let mut sep_audio = build_audio_spec(&entry);
        let mut video_audio_copy =
            can_stream_copy_audio_to_mp4(&entry.video_url, entry.probe.audio_codec.as_deref());
        let mut mode = plan_gpu_pipeline(
            backend,
            aspect,
            webcam_pos,
            webcam_crop,
            &entry.probe,
            false,
        );

        emit_progress_start("Starting GPU single-pass export...");
        let first_attempt = run_ffmpeg_gpu_pass(
            backend,
            &mode,
            &entry.video_url,
            start_sec.max(0.0),
            duration,
            sep_audio.as_ref(),
            video_audio_copy,
            output_mp4,
            on_download,
        );

        let err = match first_attempt {
            Ok(()) => {
                finish_ok(&mode);
                return Ok(());
            }
            Err(e) => e,
        };

        // Auto-refresh on HTTP 403/410 and retry direct single-pass
        let err_after_refresh = if is_http_auth_expired(&err) {
            AppLogger::info("Cached stream URL returned HTTP 403/410; refreshing stream URL and retrying...");
            entry = resolve_cached_stream_url(url, need_remote_audio, true)?;
            sep_audio = build_audio_spec(&entry);
            video_audio_copy =
                can_stream_copy_audio_to_mp4(&entry.video_url, entry.probe.audio_codec.as_deref());
            mode = plan_gpu_pipeline(
                backend,
                aspect,
                webcam_pos,
                webcam_crop,
                &entry.probe,
                false,
            );
            match run_ffmpeg_gpu_pass(
                backend,
                &mode,
                &entry.video_url,
                start_sec.max(0.0),
                duration,
                sep_audio.as_ref(),
                video_audio_copy,
                output_mp4,
                on_download,
            ) {
                Ok(()) => {
                    finish_ok(&mode);
                    return Ok(());
                }
                Err(e2) => e2,
            }
        } else {
            err
        };

        // Pure stream-copy network fallback ONLY if direct HTTP stream seeking fails (e.g. livestream/HLS)
        if is_network_stream_seek_failure(&err_after_refresh) {
            let (dl_path, pad_start) = download_youtube_range_stream_copy(
                url,
                start_sec,
                end_sec,
                local_audio_spec.is_some(),
                temp_dir,
                on_download,
            )?;
            let dl_str = dl_path.to_string_lossy().to_string();
            let dl_probe = probe_media_streams(&dl_str);
            let rel_start = (start_sec - pad_start).max(0.0);
            let fallback_audio = if dl_probe.audio_codec.is_some() && local_audio_spec.is_none() {
                None
            } else {
                local_audio_spec.as_ref()
            };
            let dl_audio_copy =
                can_stream_copy_audio_to_mp4(&dl_str, dl_probe.audio_codec.as_deref());
            let dl_mode = plan_gpu_pipeline(
                backend,
                aspect,
                webcam_pos,
                webcam_crop,
                &dl_probe,
                false,
            );

            emit_progress_start("GPU encoding stream-copied slice...");
            return match run_ffmpeg_gpu_pass(
                backend,
                &dl_mode,
                &dl_str,
                rel_start,
                duration,
                fallback_audio,
                dl_audio_copy,
                output_mp4,
                on_download,
            ) {
                Ok(()) => {
                    finish_ok(&dl_mode);
                    Ok(())
                }
                Err(e3) => Err(abort_gpu_error(e3)),
            };
        }

        return Err(abort_gpu_error(err_after_refresh));
    }

    // Path C: Audio-only source (GPU waveform render + GPU encode, zero libx264)
    if let Some(ap) = local_audio {
        let ap_str = ap.to_string_lossy().to_string();
        let copy_ok = can_stream_copy_audio_to_mp4(&ap_str, None);
        let mode = plan_gpu_pipeline(
            backend,
            aspect,
            webcam_pos,
            webcam_crop,
            &StreamProbeInfo::default(),
            true,
        );
        emit_progress_start("Starting GPU audio-visualizer export...");
        return match run_ffmpeg_gpu_pass(
            backend,
            &mode,
            &ap_str,
            start_sec.max(0.0),
            duration,
            None,
            copy_ok,
            output_mp4,
            on_download,
        ) {
            Ok(()) => {
                finish_ok(&mode);
                Ok(())
            }
            Err(err) => Err(abort_gpu_error(err)),
        };
    }

    Err("No video or audio source available to export.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gpu_only_filters_contain_zero_cpu_fallbacks() {
        let f_916 = build_vulkan_libplacebo_filter(
            ClipAspectRatio::Portrait9x16,
            WebcamPosition::BottomLeft,
            None,
        );
        assert!(f_916.starts_with("[0:v]format=vulkan,libplacebo="));
        assert!(f_916.contains("w=1080:h=1920"));
        assert!(f_916.contains("reset_sar=1:format=yuv420p"));
        assert!(!f_916.contains("hwdownload"));
        assert!(!f_916.contains("vstack"));

        let custom_crop = WebcamCropRect {
            x: 0.05,
            y: 0.45,
            w: 0.25,
            h: 0.34,
            cam_out_h: None,
        };
        let f_cam = build_vulkan_libplacebo_filter(
            ClipAspectRatio::Portrait9x16Cam,
            WebcamPosition::BottomLeft,
            Some(custom_crop),
        );
        assert!(f_cam.starts_with("[0:v]format=vulkan,split=2"));
        assert!(f_cam.contains("iw*0.250000"));
        assert!(f_cam.contains("ih*0.340000"));
        assert!(f_cam.contains("iw*0.050000"));
        assert!(f_cam.contains("ih*0.450000"));
        assert!(f_cam.contains("pos_x=0:pos_y=0:pos_w=1080:pos_h=840"));
        assert!(f_cam.contains("pos_x=0:pos_y=840:pos_w=1080:pos_h=1080"));
        assert!(f_cam.contains("libplacebo=inputs=2:w=1080:h=1920:reset_sar=1:format=yuv420p[v]"));
        assert!(!f_cam.contains("hwdownload"));
        assert!(!f_cam.contains("vstack"));

        let f_11 = build_vulkan_libplacebo_filter(
            ClipAspectRatio::Square1x1,
            WebcamPosition::BottomLeft,
            None,
        );
        assert!(f_11.contains("w=1080:h=1080"));

        let cuda_916 = build_cuda_scale_filter(ClipAspectRatio::Portrait9x16).unwrap();
        assert!(cuda_916.contains("scale_cuda=w=1080:h=1920"));
        assert!(cuda_916.contains("format=nv12"));
        assert!(!cuda_916.contains("hwdownload"));
    }

    #[test]
    fn test_compute_cuvid_crop_even_margins() {
        assert_eq!(
            compute_cuvid_crop(1920, 1080, ClipAspectRatio::Portrait9x16),
            Some((0, 0, 656, 656))
        );
        assert_eq!(
            compute_cuvid_crop(1920, 1080, ClipAspectRatio::Square1x1),
            Some((0, 0, 420, 420))
        );
        assert_eq!(
            compute_cuvid_crop(1920, 1080, ClipAspectRatio::Landscape16x9),
            None
        );
    }

    #[test]
    fn test_audio_stream_copy_compatibility() {
        assert!(can_stream_copy_audio_to_mp4("C:\\lib\\audio.m4a", None));
        assert!(can_stream_copy_audio_to_mp4("C:\\lib\\audio.mp3", None));
        assert!(!can_stream_copy_audio_to_mp4("C:\\lib\\audio.webm", None));
        assert!(!can_stream_copy_audio_to_mp4("C:\\lib\\audio.opus", None));
        assert!(can_stream_copy_audio_to_mp4("C:\\lib\\video.mkv", Some("aac")));
        assert!(!can_stream_copy_audio_to_mp4("C:\\lib\\video.mkv", Some("opus")));
    }

    #[test]
    fn test_parse_ffmpeg_export_progress() {
        let line = "frame=  180 fps=120 q=22.0 size=    4096KiB time=00:00:15.00 bitrate=2237.0kbits/s speed=4.0x";
        let (pct, speed) = parse_ffmpeg_export_progress(line, 30.0).expect("should parse");
        assert!((pct - 50.0).abs() < 0.01);
        assert_eq!(speed.as_deref(), Some("4.0x"));
    }

    #[test]
    fn test_stream_cache_key_and_invalidation() {
        let k1 = stream_cache_key("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s");
        let k2 = stream_cache_key("https://youtu.be/dQw4w9WgXcQ");
        assert_eq!(k1, "yt:dQw4w9WgXcQ");
        assert_eq!(k1, k2);

        let cache = SessionStreamCache::new();
        cache.insert(
            k1.clone(),
            CachedStreamEntry {
                video_url: "https://example.com/video".to_string(),
                audio_url: None,
                probe: StreamProbeInfo::default(),
                resolved_at: Instant::now(),
            },
        );
        assert!(cache.get_fresh(&k1, STREAM_URL_TTL).is_some());
        cache.invalidate(&k1);
        assert!(cache.get_fresh(&k1, STREAM_URL_TTL).is_none());

        stream_cache().insert(
            k1.clone(),
            CachedStreamEntry {
                video_url: "https://example.com/global".to_string(),
                audio_url: None,
                probe: StreamProbeInfo::default(),
                resolved_at: Instant::now(),
            },
        );
        stream_cache().invalidate(&k1);
        assert!(stream_cache().get_fresh(&k1, STREAM_URL_TTL).is_none());
    }

    #[test]
    fn test_parse_ffprobe_csv_order() {
        let csv = "vp9,video,1920,1080\naac,audio\n";
        let info = parse_ffprobe_csv(csv);
        assert_eq!(info.video_codec.as_deref(), Some("vp9"));
        assert_eq!(info.width, Some(1920));
        assert_eq!(info.height, Some(1080));
        assert_eq!(info.audio_codec.as_deref(), Some("aac"));
    }

    #[test]
    fn test_http_403_and_gpu_error_classification() {
        assert!(is_http_auth_expired("[https @ 0x1] HTTP error 403 Forbidden"));
        assert!(is_http_auth_expired("Server returned 410 Gone"));
        assert!(is_gpu_pipeline_error("[h264_nvenc @ 0x1] No capable devices found"));
        assert!(!is_network_stream_seek_failure(
            "[h264_nvenc @ 0x1] No capable devices found"
        ));
        assert!(is_network_stream_seek_failure(
            "[https @ 0x1] Invalid data found when processing input"
        ));
    }

    #[test]
    fn test_export_semaphore_caps_concurrency() {
        let sem = ExportSemaphore::new(3);
        let p1 = sem.acquire();
        let p2 = sem.acquire();
        let p3 = sem.acquire();
        assert_eq!(*sem.state.lock().unwrap(), 3);
        drop(p1);
        assert_eq!(*sem.state.lock().unwrap(), 2);
        drop(p2);
        drop(p3);
        assert_eq!(*sem.state.lock().unwrap(), 0);
    }

    #[test]
    fn test_freeform_webcam_split_filter_even_dimensions_and_zero_stretch() {
        let fg = build_vulkan_libplacebo_filter(
            ClipAspectRatio::Portrait9x16Cam,
            WebcamPosition::BottomLeft,
            Some(WebcamCropRect {
                x: 0.05,
                y: 0.60,
                w: 0.35,
                h: 0.32,
                cam_out_h: Some(621), // odd input must round to even 620
            }),
        );
        assert!(fg.contains("pos_w=1080:pos_h=620"));
        assert!(fg.contains("pos_x=0:pos_y=620:pos_w=1080:pos_h=1300"));
        assert!(fg.contains("1080/1300"));
    }
}
