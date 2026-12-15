use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use serde_json::Value;

use crate::core::bin_manager::{
    apply_bin_env, ffmpeg_command, ffprobe_command, portable_ytdlp_path, resolve_aria2c,
    resolve_ytdlp, wait_for_setup, ytdlp_command,
};
use crate::logger::AppLogger;
use crate::models::{apply_low_priority_no_window, format_file_size, CancellationToken, DownloadStatus};

#[derive(Debug, Clone)]
pub struct YtdlpProgressUpdate {
    pub status: DownloadStatus,
    pub progress: f32,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed: Option<String>,
    pub eta: Option<String>,
    pub message: String,
}

pub const YTDLP_PROGRESS_ARGS: &[&str] = &[
    "--newline",
    "--progress",
    "--progress-delta",
    "0.2",
    "--color",
    "no_color",
    "--progress-template",
    "download:DL_PROG|%(progress._percent_str)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.fragment_index)s|%(progress.fragment_count)s",
    "--progress-template",
    "postprocess:YTT_PP:%(progress.status)s",
];

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for ch in chars.by_ref() {
                    if ('@'..='~').contains(&ch) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn parse_optional_na_str(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("NA")
        || trimmed.eq_ignore_ascii_case("N/A")
        || trimmed.eq_ignore_ascii_case("Unknown")
        || trimmed.eq_ignore_ascii_case("Unknown B/s")
    {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn parse_optional_u64(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    trimmed
        .parse::<u64>()
        .ok()
        .or_else(|| trimmed.parse::<f64>().ok().map(|v| v.max(0.0) as u64))
}

fn build_dl_message(
    pct: f32,
    downloaded_bytes: Option<u64>,
    total_bytes: Option<u64>,
) -> String {
    match (downloaded_bytes, total_bytes) {
        (Some(dl), Some(tot)) if tot > 0 => {
            format!(
                "Downloading {:.1}% ({} / {})",
                pct,
                format_file_size(dl),
                format_file_size(tot)
            )
        }
        (Some(dl), _) if dl > 0 => {
            format!("Downloaded {}", format_file_size(dl))
        }
        _ if pct > 0.0 => format!("Downloading {:.1}%...", pct),
        _ => "Downloading...".to_string(),
    }
}

fn format_cmd_for_log(cmd: &Command) -> String {
    let prog = cmd.get_program().to_string_lossy();
    let args: Vec<String> = cmd
        .get_args()
        .map(|a| {
            let s = a.to_string_lossy();
            if s.contains(' ') {
                format!("\"{}\"", s)
            } else {
                s.to_string()
            }
        })
        .collect();
    if args.is_empty() {
        prog.to_string()
    } else {
        format!("{} {}", prog, args.join(" "))
    }
}

/// Parses structured `--progress-template` (`DL_PROG|...`) or fallback `[download]` lines from `yt-dlp`.
pub fn parse_ytdlp_progress_line(
    raw_line: &str,
    postprocess_label: &str,
) -> Option<YtdlpProgressUpdate> {
    let clean = strip_ansi(raw_line);
    let line = clean.trim();
    if line.is_empty() {
        return None;
    }

    if let Some(rest) = line.strip_prefix("DL_PROG|") {
        let parts: Vec<&str> = rest.split('|').collect();
        if parts.len() >= 6 {
            let downloaded_bytes = parse_optional_u64(parts[1]);
            let exact_total = parse_optional_u64(parts[2]).filter(|&t| t > 0);
            let est_total = parse_optional_u64(parts[3]).filter(|&t| t > 0);
            let total_bytes = exact_total.or(est_total);
            let frag_idx = parse_optional_u64(parts[4]);
            let frag_cnt = parse_optional_u64(parts[5]).filter(|&c| c > 0);

            let parsed_pct = parts[0]
                .trim()
                .trim_end_matches('%')
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|p| p.is_finite())
                .map(|p| p.clamp(0.0, 100.0));

            let progress = if let Some(p) = parsed_pct {
                p
            } else if let (Some(dl), Some(tot)) = (downloaded_bytes, total_bytes) {
                ((dl as f64 / tot as f64) * 100.0).clamp(0.0, 100.0) as f32
            } else if let (Some(fi), Some(fc)) = (frag_idx, frag_cnt) {
                ((fi as f64 / fc as f64) * 100.0).clamp(0.0, 100.0) as f32
            } else {
                0.0
            };

            let message = build_dl_message(progress, downloaded_bytes, total_bytes);
            return Some(YtdlpProgressUpdate {
                status: DownloadStatus::Downloading,
                progress,
                downloaded_bytes,
                total_bytes,
                speed: None,
                eta: None,
                message,
            });
        }
    }

    if line.starts_with("YTT_PP:")
        || line.starts_with("[ExtractAudio]")
        || line.starts_with("[Merger]")
        || line.starts_with("[Fixup")
    {
        return Some(YtdlpProgressUpdate {
            status: DownloadStatus::Processing,
            progress: 100.0,
            downloaded_bytes: None,
            total_bytes: None,
            speed: None,
            eta: None,
            message: postprocess_label.to_string(),
        });
    }

    if let Some(after_dl) = line.strip_prefix("[download]") {
        let trimmed = after_dl.trim();
        let mut pct: Option<f32> = None;
        let mut speed: Option<String> = None;

        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        for (idx, tok) in tokens.iter().enumerate() {
            if pct.is_none() && tok.ends_with('%') {
                if let Ok(v) = tok.trim_end_matches('%').parse::<f32>() {
                    pct = Some(v.clamp(0.0, 100.0));
                }
            } else if *tok == "at" {
                if let Some(s) = tokens.get(idx + 1) {
                    speed = parse_optional_na_str(s);
                }
            }
        }

        if let Some(p) = pct {
            return Some(YtdlpProgressUpdate {
                status: DownloadStatus::Downloading,
                progress: p,
                downloaded_bytes: None,
                total_bytes: None,
                speed,
                eta: None,
                message: format!("Downloading {:.1}%...", p),
            });
        }
    }

    None
}

fn parse_human_size_to_bytes(raw: &str) -> Option<u64> {
    let s = raw.trim();
    let (num_part, mult) = if let Some(v) = s.strip_suffix("GiB").or_else(|| s.strip_suffix("GB")) {
        (v, 1024.0 * 1024.0 * 1024.0)
    } else if let Some(v) = s.strip_suffix("MiB").or_else(|| s.strip_suffix("MB")) {
        (v, 1024.0 * 1024.0)
    } else if let Some(v) = s.strip_suffix("KiB").or_else(|| s.strip_suffix("KB")) {
        (v, 1024.0)
    } else if let Some(v) = s.strip_suffix('B') {
        (v, 1.0)
    } else {
        return None;
    };
    let val = num_part.trim().parse::<f64>().ok()?;
    if !val.is_finite() || val < 0.0 {
        return None;
    }
    Some((val * mult) as u64)
}

/// Parses `aria2c` console progress lines:
/// `[#2089b0 45MiB/120MiB(37%) CN:16 DL:42MiB ETA:1s]` or `(#2089b0 45.2MiB/120.5MiB (37%) CN:16 DL:42.3MiB)`.
pub fn parse_aria2c_progress_line(raw_line: &str) -> Option<YtdlpProgressUpdate> {
    let clean = strip_ansi(raw_line);
    let line = clean.trim();
    if !(line.starts_with("[#") || line.starts_with("(#")) || !line.contains("CN:") {
        return None;
    }

    let inner = line
        .trim_start_matches(&['[', '('][..])
        .trim_end_matches(&[']', ')'][..]);

    let mut downloaded_bytes: Option<u64> = None;
    let mut total_bytes: Option<u64> = None;
    let mut parsed_pct: Option<f32> = None;
    let mut speed: Option<String> = None;

    for token in inner.split_whitespace() {
        if token.contains('/') && downloaded_bytes.is_none() {
            // e.g. "45MiB/120MiB(37%)" or "45MiB/120MiB"
            let (before_pct, pct_paren) = match token.split_once('(') {
                Some((left, right)) => (left, Some(right.trim_end_matches(')'))),
                None => (token, None),
            };
            if let Some((dl_str, tot_str)) = before_pct.split_once('/') {
                downloaded_bytes = parse_human_size_to_bytes(dl_str);
                total_bytes = parse_human_size_to_bytes(tot_str);
            }
            if let Some(p_str) = pct_paren {
                if let Some(num) = p_str.strip_suffix('%') {
                    if let Ok(v) = num.trim().parse::<f32>() {
                        parsed_pct = Some(v.clamp(0.0, 100.0));
                    }
                }
            }
        } else if parsed_pct.is_none() && token.contains('%') {
            let trimmed = token.trim_matches(&['(', ')'][..]);
            if let Some(num) = trimmed.strip_suffix('%') {
                if let Ok(v) = num.trim().parse::<f32>() {
                    parsed_pct = Some(v.clamp(0.0, 100.0));
                }
            }
        } else if let Some(dl_spd) = token.strip_prefix("DL:") {
            let clean_spd = dl_spd.trim();
            if !clean_spd.is_empty() && clean_spd != "0B" {
                speed = Some(format!("{}/s", clean_spd));
            }
        }
    }

    let progress = if let Some(p) = parsed_pct {
        p
    } else if let (Some(dl), Some(tot)) = (downloaded_bytes, total_bytes) {
        if tot > 0 {
            ((dl as f64 / tot as f64) * 100.0).clamp(0.0, 100.0) as f32
        } else {
            0.0
        }
    } else {
        return None;
    };

    let message = build_dl_message(progress, downloaded_bytes, total_bytes);
    Some(YtdlpProgressUpdate {
        status: DownloadStatus::Downloading,
        progress,
        downloaded_bytes,
        total_bytes,
        speed,
        eta: None,
        message,
    })
}

/// Detects `aria2c` in portable `<bin_dir>` first, then on system `PATH`.
pub fn find_aria2c_binary() -> Option<PathBuf> {
    resolve_aria2c()
}

fn parse_hms_to_secs(hms: &str) -> Option<f64> {
    let parts: Vec<&str> = hms.trim().split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let hrs: f64 = parts[0].parse().ok()?;
    let mins: f64 = parts[1].parse().ok()?;
    let secs: f64 = parts[2].parse().ok()?;
    Some(hrs * 3600.0 + mins * 60.0 + secs)
}

fn extract_ffmpeg_kv<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let idx = line.find(key)?;
    let rest = line[idx + key.len()..].trim_start();
    rest.split_whitespace().next()
}

/// Parses FFmpeg stderr progress lines (e.g., when `yt-dlp --download-sections` invokes FFmpeg).
pub fn parse_ffmpeg_progress_line(
    raw_line: &str,
    expected_duration_secs: f64,
) -> Option<YtdlpProgressUpdate> {
    let clean = strip_ansi(raw_line);
    let line = clean.trim();
    if !line.contains("time=") || !line.contains("size=") {
        return None;
    }

    let time_secs = extract_ffmpeg_kv(line, "time=").and_then(parse_hms_to_secs);
    let speed = extract_ffmpeg_kv(line, "speed=").and_then(parse_optional_na_str);
    let size_bytes = extract_ffmpeg_kv(line, "size=").and_then(|trimmed| {
        if let Some(kb_str) = trimmed
            .strip_suffix("KiB")
            .or_else(|| trimmed.strip_suffix("kB"))
        {
            kb_str.trim().parse::<u64>().ok().map(|kb| kb * 1024)
        } else if let Some(mb_str) = trimmed
            .strip_suffix("MiB")
            .or_else(|| trimmed.strip_suffix("MB"))
        {
            mb_str
                .trim()
                .parse::<f64>()
                .ok()
                .map(|mb| (mb * 1024.0 * 1024.0) as u64)
        } else {
            None
        }
    });

    let t = time_secs?;
    let progress = if expected_duration_secs > 0.1 {
        ((t / expected_duration_secs) * 100.0).clamp(0.0, 99.0) as f32
    } else {
        0.0
    };

    let msg = match (progress > 0.0, size_bytes) {
        (true, Some(sz)) => format!("Downloading slice {:.1}% ({})", progress, format_file_size(sz)),
        (true, None) => format!("Downloading slice {:.1}%...", progress),
        (false, Some(sz)) => format!("Downloading slice ({})...", format_file_size(sz)),
        (false, None) => "Downloading clip slice...".to_string(),
    };

    Some(YtdlpProgressUpdate {
        status: DownloadStatus::Downloading,
        progress,
        downloaded_bytes: size_bytes,
        total_bytes: None,
        speed,
        eta: None,
        message: msg,
    })
}

fn read_stream_chunks<R: Read, F: FnMut(&str)>(mut reader: R, mut on_line: F) {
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

fn monotonic_clamp(max_bits: &AtomicU32, val: f32) -> f32 {
    let clamped = if val.is_finite() {
        val.clamp(0.0, 100.0)
    } else {
        0.0
    };
    loop {
        let cur_bits = max_bits.load(Ordering::Relaxed);
        let cur = f32::from_bits(cur_bits);
        let next = cur.max(clamped);
        if next == cur {
            return cur;
        }
        if max_bits
            .compare_exchange_weak(cur_bits, next.to_bits(), Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            return next;
        }
    }
}

fn should_log_dl_milestone(last_pct_bucket: &AtomicI32, progress: f32) -> bool {
    let bucket = ((progress / 5.0).floor() as i32) * 5;
    loop {
        let prev = last_pct_bucket.load(Ordering::Relaxed);
        if bucket <= prev {
            return false;
        }
        if last_pct_bucket
            .compare_exchange_weak(prev, bucket, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            return true;
        }
    }
}

/// Executes a `yt-dlp` command while streaming real-time stdout/stderr download progress & CMD logs.
pub fn run_ytdlp_streaming<F>(
    mut cmd: Command,
    cancel_token: Option<&Arc<CancellationToken>>,
    err_context: &str,
    postprocess_label: &str,
    expected_duration_secs: f64,
    on_progress: F,
) -> Result<Output, String>
where
    F: Fn(YtdlpProgressUpdate) + Send + Sync + 'static,
{
    if cancel_token.is_some_and(|t| t.is_cancelled()) {
        return Err("Cancelled by user".to_string());
    }

    AppLogger::emit_cmd_line("CMD", "info", format_cmd_for_log(&cmd));
    apply_bin_env(&mut cmd);
    apply_low_priority_no_window(&mut cmd);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("{}: {}", err_context, e))?;

    if let Some(tok) = cancel_token {
        tok.set_child_pid(Some(child.id()));
    }

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let cb = Arc::new(on_progress);
    let max_progress_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
    let last_logged_bucket = Arc::new(AtomicI32::new(-1));

    let cb_out = Arc::clone(&cb);
    let max_out = Arc::clone(&max_progress_bits);
    let bucket_out = Arc::clone(&last_logged_bucket);
    let pp_label_out = postprocess_label.to_string();
    let stdout_handle = thread::spawn(move || {
        let mut collected = String::new();
        if let Some(pipe) = stdout_pipe {
            read_stream_chunks(pipe, |line| {
                collected.push_str(line);
                collected.push('\n');
                if let Some(mut update) = parse_ytdlp_progress_line(line, &pp_label_out)
                    .or_else(|| parse_aria2c_progress_line(line))
                {
                    if matches!(update.status, DownloadStatus::Downloading) {
                        update.progress = monotonic_clamp(&max_out, update.progress);
                        update.message = build_dl_message(
                            update.progress,
                            update.downloaded_bytes,
                            update.total_bytes,
                        );
                        if should_log_dl_milestone(&bucket_out, update.progress) {
                            AppLogger::emit_cmd_line("YT-DLP", "stdout", &update.message);
                        }
                    } else {
                        AppLogger::emit_cmd_line("YT-DLP", "stdout", &update.message);
                    }
                    cb_out(update);
                } else {
                    AppLogger::emit_cmd_line("YT-DLP", "stdout", line);
                }
            });
        }
        collected.into_bytes()
    });

    let cb_err = Arc::clone(&cb);
    let max_err = Arc::clone(&max_progress_bits);
    let bucket_err = Arc::clone(&last_logged_bucket);
    let pp_label_err = postprocess_label.to_string();
    let stderr_handle = thread::spawn(move || {
        let mut collected = String::new();
        if let Some(pipe) = stderr_pipe {
            read_stream_chunks(pipe, |line| {
                collected.push_str(line);
                collected.push('\n');
                if let Some(mut update) = parse_ytdlp_progress_line(line, &pp_label_err)
                    .or_else(|| parse_aria2c_progress_line(line))
                {
                    if matches!(update.status, DownloadStatus::Downloading) {
                        update.progress = monotonic_clamp(&max_err, update.progress);
                        if should_log_dl_milestone(&bucket_err, update.progress) {
                            AppLogger::emit_cmd_line("YT-DLP", "stderr", &update.message);
                        }
                    } else {
                        AppLogger::emit_cmd_line("YT-DLP", "stderr", &update.message);
                    }
                    cb_err(update);
                } else if let Some(mut ff_upd) =
                    parse_ffmpeg_progress_line(line, expected_duration_secs)
                {
                    ff_upd.progress = monotonic_clamp(&max_err, ff_upd.progress);
                    if should_log_dl_milestone(&bucket_err, ff_upd.progress) {
                        AppLogger::emit_cmd_line("FFMPEG", "stderr", &ff_upd.message);
                    }
                    cb_err(ff_upd);
                } else {
                    let src = if line.contains("frame=") || line.contains("ffmpeg") {
                        "FFMPEG"
                    } else {
                        "YT-DLP"
                    };
                    AppLogger::emit_cmd_line(src, "stderr", line);
                }
            });
        }
        collected.into_bytes()
    });

    let status = loop {
        if cancel_token.is_some_and(|t| t.is_cancelled()) {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(tok) = cancel_token {
                tok.set_child_pid(None);
            }
            let _ = stdout_handle.join();
            let _ = stderr_handle.join();
            return Err("Cancelled by user".to_string());
        }

        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => thread::sleep(Duration::from_millis(40)),
            Err(e) => {
                if let Some(tok) = cancel_token {
                    tok.set_child_pid(None);
                }
                return Err(format!("{}: {}", err_context, e));
            }
        }
    };

    if let Some(tok) = cancel_token {
        tok.set_child_pid(None);
    }

    let stdout_bytes = stdout_handle.join().unwrap_or_default();
    let stderr_bytes = stderr_handle.join().unwrap_or_default();

    if cancel_token.is_some_and(|t| t.is_cancelled()) {
        return Err("Cancelled by user".to_string());
    }

    Ok(Output {
        status,
        stdout: stdout_bytes,
        stderr: stderr_bytes,
    })
}

#[allow(dead_code)]
pub struct DownloadedMedia {
    pub audio_path: PathBuf,
    pub video_path: Option<PathBuf>,
    pub is_video: bool,
    pub is_session_cached_mp3: bool,
    pub title: String,
    pub channel: String,
    pub channel_id: Option<String>,
    pub thumbnail_url: Option<String>,
    pub duration: f64,
}

fn sanitize_channel_id(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(96)
        .collect()
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AppUpdateReport {
    pub ytdlp_status: String,
    pub app_current_version: String,
    pub app_latest_version: Option<String>,
    pub app_update_available: bool,
    pub release_url: Option<String>,
    pub repo_configured: bool,
    pub summary: String,
}

pub fn normalize_github_repo(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let stripped = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .or_else(|| trimmed.strip_prefix("github.com/"))
        .unwrap_or(trimmed);
    let clean = stripped.strip_suffix(".git").unwrap_or(stripped).trim_matches('/');
    let mut parts = clean.split('/').filter(|s| !s.is_empty());
    let owner = parts.next()?;
    let repo = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    Some(format!("{}/{}", owner, repo))
}

pub fn parse_semver_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let cleaned = raw.trim().trim_start_matches(['v', 'V']);
    let core = cleaned.split(['-', '+']).next()?.trim();
    if core.is_empty() {
        return None;
    }
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_semver(current: &str, latest: &str) -> bool {
    match (parse_semver_tuple(current), parse_semver_tuple(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

pub struct Downloader;

impl Downloader {
    pub fn new() -> Self {
        Self
    }

    /// Removes previous session's cached MP3 file (and any leftover files in `session_cache_dir`)
    /// so disk space never grows across URL transcription jobs.
    pub fn clean_session_cache(session_cache_dir: &Path) {
        if let Ok(entries) = std::fs::read_dir(session_cache_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }

    fn run_cancellable(
        mut cmd: Command,
        cancel_token: &Arc<CancellationToken>,
        err_context: &str,
        log_source: &str,
    ) -> Result<std::process::Output, String> {
        if cancel_token.is_cancelled() {
            return Err("Cancelled by user".to_string());
        }

        AppLogger::emit_cmd_line("CMD", "info", format_cmd_for_log(&cmd));
        apply_bin_env(&mut cmd);
        apply_low_priority_no_window(&mut cmd);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("{}: {}", err_context, e))?;
        cancel_token.set_child_pid(Some(child.id()));

        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let src_err = log_source.to_string();

        let stdout_handle = thread::spawn(move || {
            let mut collected = String::new();
            if let Some(pipe) = stdout_pipe {
                read_stream_chunks(pipe, |line| {
                    collected.push_str(line);
                    collected.push('\n');
                });
            }
            collected.into_bytes()
        });

        let stderr_handle = thread::spawn(move || {
            let mut collected = String::new();
            if let Some(pipe) = stderr_pipe {
                read_stream_chunks(pipe, |line| {
                    collected.push_str(line);
                    collected.push('\n');
                    AppLogger::emit_cmd_line(&src_err, "stderr", line);
                });
            }
            collected.into_bytes()
        });

        let status = loop {
            if cancel_token.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                cancel_token.set_child_pid(None);
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return Err("Cancelled by user".to_string());
            }
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => thread::sleep(Duration::from_millis(40)),
                Err(e) => {
                    cancel_token.set_child_pid(None);
                    return Err(format!("{}: {}", err_context, e));
                }
            }
        };
        cancel_token.set_child_pid(None);

        let stdout = stdout_handle.join().unwrap_or_default();
        let stderr = stderr_handle.join().unwrap_or_default();

        if cancel_token.is_cancelled() {
            return Err("Cancelled by user".to_string());
        }

        Ok(Output {
            status,
            stdout,
            stderr,
        })
    }

    /// Runs `<bin_dir>/yt-dlp.exe -U` when using the portable binary, otherwise falls back cleanly
    /// to system `yt-dlp -U` or `python -m pip install -U yt-dlp`.
    pub fn update_ytdlp() -> Result<String, String> {
        let _ = wait_for_setup(None);

        if let Some(portable_bin) = portable_ytdlp_path() {
            let mut cmd = Command::new(&portable_bin);
            cmd.arg("-U");
            AppLogger::emit_cmd_line("CMD", "info", format!("\"{}\" -U", portable_bin.display()));
            apply_bin_env(&mut cmd);
            apply_low_priority_no_window(&mut cmd);
            cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

            let out = cmd
                .output()
                .map_err(|e| format!("Failed to run portable yt-dlp -U: {}", e))?;
            let stdout_s = String::from_utf8_lossy(&out.stdout);
            let stderr_s = String::from_utf8_lossy(&out.stderr);
            for line in stdout_s.lines() {
                AppLogger::emit_cmd_line("YT-DLP", "stdout", line);
            }
            for line in stderr_s.lines() {
                AppLogger::emit_cmd_line("YT-DLP", "stderr", line);
            }
            if !out.status.success() {
                let err_detail = stderr_s.trim();
                let msg = if err_detail.is_empty() {
                    stdout_s.trim().to_string()
                } else {
                    err_detail.to_string()
                };
                let err = format!("Portable yt-dlp update failed: {}", msg);
                AppLogger::error(&err, None);
                return Err(err);
            }
            let summary = stdout_s
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("yt-dlp is up to date")
                .trim()
                .to_string();
            AppLogger::info(format!("yt-dlp update finished: {}", summary));
            return Ok(summary);
        }

        let ytdlp_bin = resolve_ytdlp().unwrap_or_else(|| PathBuf::from("yt-dlp"));
        let mut cmd = Command::new(&ytdlp_bin);
        cmd.arg("-U");
        AppLogger::emit_cmd_line("CMD", "info", format!("\"{}\" -U", ytdlp_bin.display()));
        apply_bin_env(&mut cmd);
        apply_low_priority_no_window(&mut cmd);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let mut use_pip = false;
        let mut summary = String::new();

        match cmd.output() {
            Ok(out) => {
                let stdout_s = String::from_utf8_lossy(&out.stdout);
                let stderr_s = String::from_utf8_lossy(&out.stderr);
                for line in stdout_s.lines() {
                    AppLogger::emit_cmd_line("YT-DLP", "stdout", line);
                }
                for line in stderr_s.lines() {
                    AppLogger::emit_cmd_line("YT-DLP", "stderr", line);
                }
                let combined = format!("{}\n{}", stdout_s, stderr_s);
                if combined.to_ascii_lowercase().contains("installed yt-dlp with pip")
                    || combined.to_ascii_lowercase().contains("wheel from pypi")
                    || !out.status.success()
                {
                    use_pip = true;
                } else {
                    summary = stdout_s.lines().last().unwrap_or("yt-dlp is up to date").to_string();
                }
            }
            Err(_) => {
                use_pip = true;
            }
        }

        if use_pip {
            let mut pip_cmd = Command::new("python");
            pip_cmd.args(["-m", "pip", "install", "-U", "yt-dlp"]);
            AppLogger::emit_cmd_line("CMD", "info", "python -m pip install -U yt-dlp");
            apply_bin_env(&mut pip_cmd);
            apply_low_priority_no_window(&mut pip_cmd);
            pip_cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

            let mut child = pip_cmd
                .spawn()
                .map_err(|e| format!("Failed to launch pip to update yt-dlp: {}", e))?;
            let stdout_pipe = child.stdout.take();
            let stderr_pipe = child.stderr.take();

            let out_h = thread::spawn(move || {
                let mut collected = String::new();
                if let Some(pipe) = stdout_pipe {
                    read_stream_chunks(pipe, |line| {
                        collected.push_str(line);
                        collected.push('\n');
                        AppLogger::emit_cmd_line("YT-DLP", "stdout", line);
                    });
                }
                collected
            });
            let err_h = thread::spawn(move || {
                let mut collected = String::new();
                if let Some(pipe) = stderr_pipe {
                    read_stream_chunks(pipe, |line| {
                        collected.push_str(line);
                        collected.push('\n');
                        AppLogger::emit_cmd_line("YT-DLP", "stderr", line);
                    });
                }
                collected
            });

            let status = child
                .wait()
                .map_err(|e| format!("Failed waiting for pip update: {}", e))?;
            let out_txt = out_h.join().unwrap_or_default();
            let err_txt = err_h.join().unwrap_or_default();
            if !status.success() {
                let err = format!("yt-dlp update failed: {}", err_txt.trim());
                AppLogger::error(&err, None);
                return Err(err);
            }
            summary = out_txt
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("yt-dlp updated via pip")
                .trim()
                .to_string();
        }

        AppLogger::info(format!("yt-dlp update finished: {}", summary));
        Ok(summary)
    }

    /// Checks latest GitHub Release against `current_version` when `repo` is configured.
    pub fn check_github_release(
        repo: &str,
        current_version: &str,
    ) -> Result<(Option<String>, bool, Option<String>), String> {
        let Some(owner_repo) = normalize_github_repo(repo) else {
            return Ok((None, false, None));
        };

        let api_url = format!("https://api.github.com/repos/{}/releases/latest", owner_repo);
        let py_script = r#"
import json, sys, urllib.request
url = sys.argv[1]
req = urllib.request.Request(url, headers={"Accept": "application/vnd.github+json", "User-Agent": "AIYouTubeCliper"})
with urllib.request.urlopen(req, timeout=12) as resp:
    data = json.loads(resp.read().decode("utf-8"))
assets = data.get("assets") or []
dl_url = None
for a in assets:
    name = (a.get("name") or "").lower()
    if name.endswith((".exe", ".msi", ".zip", ".dmg", ".appimage")):
        dl_url = a.get("browser_download_url")
        break
print(json.dumps({
    "tag_name": data.get("tag_name") or "",
    "html_url": data.get("html_url") or "",
    "download_url": dl_url or data.get("html_url") or ""
}))
"#;

        let mut cmd = Command::new("python");
        cmd.args(["-c", py_script, &api_url]);
        apply_low_priority_no_window(&mut cmd);
        let out = cmd
            .output()
            .map_err(|e| format!("Failed to launch GitHub update check: {}", e))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                "GitHub Releases API check failed".to_string()
            } else {
                err
            });
        }

        let stdout_s = String::from_utf8_lossy(&out.stdout);
        let parsed: Value = serde_json::from_str(stdout_s.trim())
            .map_err(|e| format!("Invalid GitHub Release response: {}", e))?;
        let tag = parsed["tag_name"].as_str().unwrap_or("").trim().to_string();
        let release_url = parsed["download_url"]
            .as_str()
            .or_else(|| parsed["html_url"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        if tag.is_empty() {
            return Ok((None, false, release_url));
        }

        let update_available = is_newer_semver(current_version, &tag);
        Ok((Some(tag), update_available, release_url))
    }

    /// Downloads YouTube thumbnail (`maxresdefault` -> `hqdefault` -> fallback URL) atomically.
    pub fn fetch_youtube_thumbnail_to_file(
        video_id: Option<&str>,
        fallback_url: Option<&str>,
        out_jpg: &Path,
    ) -> Result<(), String> {
        let mut candidates: Vec<String> = Vec::new();
        if let Some(vid) = video_id.map(str::trim).filter(|s| !s.is_empty()) {
            candidates.push(format!("https://i.ytimg.com/vi/{}/maxresdefault.jpg", vid));
            candidates.push(format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", vid));
        }
        if let Some(fb) = fallback_url.map(str::trim).filter(|s| s.starts_with("http")) {
            candidates.push(fb.to_string());
        }
        if candidates.is_empty() {
            return Err("No thumbnail URL candidates available".to_string());
        }

        if let Some(parent) = out_jpg.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create thumbnail directory: {}", e))?;
        }

        let py_script = r#"
import os, sys, urllib.request
out_path = sys.argv[1]
urls = sys.argv[2:]
tmp_path = out_path + ".part"
for u in urls:
    try:
        req = urllib.request.Request(u, headers={"User-Agent": "AIYouTubeCliper/1.0"})
        with urllib.request.urlopen(req, timeout=10) as resp:
            if getattr(resp, "status", 200) != 200:
                continue
            data = resp.read()
            if len(data) < 2048 or not data.startswith(b"\xff\xd8"):
                continue
            with open(tmp_path, "wb") as f:
                f.write(data)
            os.replace(tmp_path, out_path)
            sys.exit(0)
    except Exception:
        continue
sys.exit(1)
"#;

        let mut cmd = Command::new("python");
        cmd.args(["-c", py_script])
            .arg(out_jpg)
            .args(&candidates);
        apply_low_priority_no_window(&mut cmd);
        let out = cmd
            .output()
            .map_err(|e| format!("Failed to launch thumbnail fetcher: {}", e))?;
        if out.status.success() && out_jpg.exists() {
            Ok(())
        } else {
            Err("Could not download a valid JPEG thumbnail".to_string())
        }
    }

    /// Probes exact media duration in seconds via ffprobe (throttled priority).
    pub fn probe_duration(file_path: &Path) -> Option<f64> {
        let mut cmd = ffprobe_command();
        cmd.args([
            "-v", "error",
            "-show_entries", "format=duration",
            "-of", "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(file_path);
        apply_low_priority_no_window(&mut cmd);

        let output = cmd.output().ok()?;
        if output.status.success() {
            let s = String::from_utf8_lossy(&output.stdout);
            s.trim().parse::<f64>().ok()
        } else {
            None
        }
    }

    /// Checks if a file path has a video extension.
    pub fn is_video_file(path: &Path) -> bool {
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        matches!(ext.as_str(), "mp4" | "mkv" | "mov" | "webm" | "avi" | "flv" | "ts" | "m4v" | "wmv" | "3gp")
    }

    /// Checks if a file path has any supported audio or video extension.
    pub fn is_supported_media_file(path: &Path) -> bool {
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        matches!(
            ext.as_str(),
            "mp4" | "mkv" | "mov" | "webm" | "avi" | "flv" | "ts" | "m4v" | "wmv" | "3gp"
                | "mp3" | "wav" | "m4a" | "aac" | "flac" | "ogg" | "opus"
        )
    }

    /// Extracts clean MP3 audio track from a local video using FFmpeg (-threads 2, Below Normal priority).
    pub fn extract_audio_from_video(
        video_path: &Path,
        output_mp3: &Path,
        cancel_token: &Arc<CancellationToken>,
    ) -> Result<(), String> {
        let mut cmd = ffmpeg_command();
        cmd.args(["-y", "-threads", "2", "-i"])
            .arg(video_path)
            .args(["-vn", "-acodec", "libmp3lame", "-q:a", "2"])
            .arg(output_mp3);

        let output = Self::run_cancellable(
            cmd,
            cancel_token,
            "Failed to invoke ffmpeg. Ensure FFmpeg is installed and in PATH",
            "FFMPEG",
        )?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(format!("FFmpeg failed to extract audio from video: {}", err));
        }
        Ok(())
    }

    /// MP3-first workflow for URLs (cleaning previous session cache) or direct local audio/video handling.
    pub fn fetch_audio<F, D>(
        &self,
        url_or_path: &str,
        session_cache_dir: &Path,
        cancel_token: &Arc<CancellationToken>,
        progress_callback: F,
        download_callback: D,
    ) -> Result<DownloadedMedia, String>
    where
        F: Fn(f32, String) + Send + Sync + 'static,
        D: Fn(String, YtdlpProgressUpdate) + Send + Sync + 'static,
    {
        if cancel_token.is_cancelled() {
            return Err("Cancelled by user".to_string());
        }

        std::fs::create_dir_all(session_cache_dir)
            .map_err(|e| format!("Failed to create session cache dir: {}", e))?;

        // 1. Local file handling
        let local_path = PathBuf::from(url_or_path.trim());
        if local_path.exists() && local_path.is_file() {
            let title = local_path.file_stem().and_then(|s| s.to_str()).unwrap_or("Local Media").to_string();
            let duration = Self::probe_duration(&local_path).unwrap_or(0.0);

            if Self::is_video_file(&local_path) {
                progress_callback(10.0, format!("Extracting audio from '{}' (FFmpeg -threads 2)...", title));
                if local_path.parent() != Some(session_cache_dir) {
                    Self::clean_session_cache(session_cache_dir);
                }

                let clean_name = title.replace(|c: char| !c.is_alphanumeric() && c != '_' && c != '-', "");
                let target_mp3 = session_cache_dir.join(format!("{}_session.mp3", if clean_name.is_empty() { "video" } else { &clean_name }));

                Self::extract_audio_from_video(&local_path, &target_mp3, cancel_token)?;

                let audio_duration = Self::probe_duration(&target_mp3).unwrap_or(duration);
                progress_callback(100.0, "Video audio extracted cleanly.".to_string());

                return Ok(DownloadedMedia {
                    audio_path: target_mp3,
                    video_path: Some(local_path),
                    is_video: true,
                    is_session_cached_mp3: true,
                    title,
                    channel: "Local Video".to_string(),
                    channel_id: None,
                    thumbnail_url: None,
                    duration: audio_duration,
                });
            } else {
                progress_callback(100.0, "Using local audio file directly.".to_string());
                return Ok(DownloadedMedia {
                    audio_path: local_path,
                    video_path: None,
                    is_video: false,
                    is_session_cached_mp3: false,
                    title,
                    channel: "Local Audio".to_string(),
                    channel_id: None,
                    thumbnail_url: None,
                    duration,
                });
            }
        }

        // 2. URL Mode: clean previous session cache, fetch metadata, download native audio directly (no FFmpeg re-encode)
        let download_cb = Arc::new(download_callback);
        let progress_cb = Arc::new(progress_callback);
        let emit_failure = |title: &str, err: &str| {
            let is_cancel = cancel_token.is_cancelled() || err.contains("Cancelled by user");
            download_cb(
                title.to_string(),
                YtdlpProgressUpdate {
                    status: if is_cancel {
                        DownloadStatus::Cancelled
                    } else {
                        DownloadStatus::Error
                    },
                    progress: 0.0,
                    downloaded_bytes: None,
                    total_bytes: None,
                    speed: None,
                    eta: None,
                    message: if is_cancel {
                        "Download cancelled".to_string()
                    } else {
                        err.to_string()
                    },
                },
            );
        };

        Self::clean_session_cache(session_cache_dir);
        AppLogger::info("Cleared previous session audio cache.");
        progress_cb(0.0, "Fetching media metadata...".to_string());
        download_cb(
            "Fetching media info...".to_string(),
            YtdlpProgressUpdate {
                status: DownloadStatus::Starting,
                progress: 0.0,
                downloaded_bytes: None,
                total_bytes: None,
                speed: None,
                eta: None,
                message: "Fetching media metadata...".to_string(),
            },
        );

        let (mut meta_cmd, _) = ytdlp_command();
        meta_cmd.args([
            "--dump-json",
            "--no-warnings",
            "--no-playlist",
            url_or_path.trim(),
        ]);

        let meta_output = match Self::run_cancellable(
            meta_cmd,
            cancel_token,
            "Failed to execute yt-dlp metadata command",
            "YT-DLP",
        ) {
            Ok(out) => out,
            Err(e) => {
                emit_failure("Media Download", &e);
                return Err(e);
            }
        };

        if !meta_output.status.success() {
            let err = format!(
                "yt-dlp failed to fetch video info: {}",
                String::from_utf8_lossy(&meta_output.stderr)
            );
            emit_failure("Media Download", &err);
            return Err(err);
        }

        let meta_json_str = String::from_utf8_lossy(&meta_output.stdout);
        let meta_val: Value = match serde_json::from_str(&meta_json_str) {
            Ok(v) => v,
            Err(e) => {
                let err = format!("Failed to parse video metadata JSON: {}", e);
                emit_failure("Media Download", &err);
                return Err(err);
            }
        };

        let title = meta_val["title"].as_str().unwrap_or("Livestream Audio").to_string();
        let channel = meta_val["uploader"]
            .as_str()
            .or(meta_val["channel"].as_str())
            .unwrap_or("Unknown Channel")
            .to_string();
        let channel_id = meta_val["channel_id"]
            .as_str()
            .or_else(|| meta_val["uploader_id"].as_str())
            .map(sanitize_channel_id)
            .filter(|s| !s.is_empty());
        let thumbnail_url = meta_val["thumbnail"]
            .as_str()
            .map(str::trim)
            .filter(|s| s.starts_with("http"))
            .map(|s| s.to_string());
        let duration = meta_val["duration"].as_f64().unwrap_or(0.0);

        progress_cb(0.0, format!("Downloading native audio for: {}...", title));
        download_cb(
            title.clone(),
            YtdlpProgressUpdate {
                status: DownloadStatus::Downloading,
                progress: 0.0,
                downloaded_bytes: None,
                total_bytes: None,
                speed: None,
                eta: None,
                message: "Starting native audio download...".to_string(),
            },
        );

        let output_template = session_cache_dir.join("audio.%(ext)s");
        let aria2c_bin = find_aria2c_binary();

        let (mut dl_cmd, _) = ytdlp_command();
        dl_cmd.args(YTDLP_PROGRESS_ARGS);
        dl_cmd.args([
            "-f", "bestaudio[ext=m4a]/bestaudio[ext=webm]/bestaudio",
            "--no-playlist",
            "--no-warnings",
            "--concurrent-fragments", "8",
            "--http-chunk-size", "10M",
            "--retries", "3",
            "--fragment-retries", "3",
            "--no-part",
        ]);
        if let Some(ref aria_path) = aria2c_bin {
            AppLogger::info("aria2c detected: downloading native audio with 16 parallel connections.");
            dl_cmd.arg("--downloader").arg(aria_path).args([
                "--downloader-args",
                "aria2c:-x 16 -s 16 -k 1M --file-allocation=none --summary-interval=1 --console-log-level=notice",
            ]);
        } else {
            AppLogger::info_keyed(
                "aria2c_missing",
                "aria2c not found on PATH; using native yt-dlp downloader (install aria2c for 16-connection speeds).",
            );
        }
        dl_cmd.arg("-o").arg(&output_template).arg(url_or_path.trim());

        let title_for_cb = title.clone();
        let dl_cb_stream = Arc::clone(&download_cb);
        let prog_cb_stream = Arc::clone(&progress_cb);
        let dl_output = match run_ytdlp_streaming(
            dl_cmd,
            Some(cancel_token),
            "Failed to run yt-dlp native audio download",
            "Finalizing native audio...",
            duration,
            move |update| {
                let stage_pct = if matches!(update.status, DownloadStatus::Processing) {
                    100.0
                } else {
                    update.progress.clamp(0.0, 100.0)
                };
                prog_cb_stream(stage_pct, update.message.clone());
                dl_cb_stream(title_for_cb.clone(), update);
            },
        ) {
            Ok(out) => out,
            Err(e) => {
                emit_failure(&title, &e);
                return Err(e);
            }
        };

        if !dl_output.status.success() {
            let err = format!(
                "yt-dlp native audio download failed: {}",
                String::from_utf8_lossy(&dl_output.stderr)
            );
            emit_failure(&title, &err);
            return Err(err);
        }

        let preferred_exts = ["m4a", "webm", "opus", "mp3", "ogg", "aac", "wav", "flac"];
        let mut resolved_audio: Option<PathBuf> = preferred_exts
            .iter()
            .map(|ext| session_cache_dir.join(format!("audio.{}", ext)))
            .find(|p| p.exists() && p.is_file());

        if resolved_audio.is_none() {
            if let Ok(files) = std::fs::read_dir(session_cache_dir) {
                for file in files.flatten() {
                    let p = file.path();
                    if p.is_file() {
                        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                        if !ext.eq_ignore_ascii_case("part")
                            && !ext.eq_ignore_ascii_case("json")
                            && !ext.eq_ignore_ascii_case("ytdl")
                        {
                            resolved_audio = Some(p);
                            break;
                        }
                    }
                }
            }
        }

        let resolved_audio = match resolved_audio {
            Some(p) => p,
            None => {
                let err = format!(
                    "Expected native audio file not found after download in: {}",
                    session_cache_dir.display()
                );
                emit_failure(&title, &err);
                return Err(err);
            }
        };

        let audio_size = std::fs::metadata(&resolved_audio).map(|m| m.len()).ok();
        let probed_dur = Self::probe_duration(&resolved_audio).unwrap_or(duration);
        let ext_label = resolved_audio
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("audio")
            .to_uppercase();
        progress_cb(100.0, format!("Native {} audio ready.", ext_label));
        download_cb(
            title.clone(),
            YtdlpProgressUpdate {
                status: DownloadStatus::Completed,
                progress: 100.0,
                downloaded_bytes: audio_size,
                total_bytes: audio_size,
                speed: None,
                eta: None,
                message: format!("Native {} audio ready", ext_label),
            },
        );

        Ok(DownloadedMedia {
            audio_path: resolved_audio,
            video_path: None,
            is_video: false,
            is_session_cached_mp3: true,
            title,
            channel,
            channel_id,
            thumbnail_url,
            duration: probed_dur,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_dl_prog_template_line() {
        let line = "\x1b[0;32mDL_PROG| 45.2%|5242880|11598400|NA|NA|NA\x1b[0m";
        let upd = parse_ytdlp_progress_line(line, "Finalizing...").expect("should parse");
        assert_eq!(upd.status, DownloadStatus::Downloading);
        assert!((upd.progress - 45.2).abs() < 0.01);
        assert_eq!(upd.downloaded_bytes, Some(5242880));
        assert_eq!(upd.total_bytes, Some(11598400));
        assert_eq!(upd.eta, None);
    }

    #[test]
    fn test_parse_dl_prog_estimate_and_fragment_fallbacks() {
        let est_line = "DL_PROG|NA|2621440|NA|5242880|NA|NA";
        let est_upd = parse_ytdlp_progress_line(est_line, "Finalizing...").expect("should parse");
        assert_eq!(est_upd.status, DownloadStatus::Downloading);
        assert!((est_upd.progress - 50.0).abs() < 0.01);

        let frag_line = "DL_PROG|NA|NA|NA|NA|3|10";
        let frag_upd = parse_ytdlp_progress_line(frag_line, "Finalizing...").expect("should parse");
        assert_eq!(frag_upd.status, DownloadStatus::Downloading);
        assert!((frag_upd.progress - 30.0).abs() < 0.01);
    }

    #[test]
    fn test_monotonic_clamp_prevents_regressions() {
        let max_bits = AtomicU32::new(0.0f32.to_bits());
        assert!((monotonic_clamp(&max_bits, 42.5) - 42.5).abs() < 0.01);
        assert!((monotonic_clamp(&max_bits, 18.0) - 42.5).abs() < 0.01);
        assert!((monotonic_clamp(&max_bits, 120.0) - 100.0).abs() < 0.01);
    }

    #[test]
    fn test_parse_ytdlp_fallback_download_and_postprocess() {
        let dl = "[download]  72.4% of ~ 18.50MiB at  3.10MiB/s ETA 00:02";
        let upd = parse_ytdlp_progress_line(dl, "Finalizing...").expect("should parse");
        assert_eq!(upd.status, DownloadStatus::Downloading);
        assert!((upd.progress - 72.4).abs() < 0.01);
        assert_eq!(upd.eta, None);

        let pp = "[Merger] Merging formats";
        let pp_upd = parse_ytdlp_progress_line(pp, "Finalizing...").expect("should parse");
        assert_eq!(pp_upd.status, DownloadStatus::Processing);
        assert_eq!(pp_upd.message, "Finalizing...");
    }

    #[test]
    fn test_parse_ffmpeg_progress_line() {
        let line = "frame=  120 fps= 60 q=28.0 size=    2048KiB time=00:00:15.00 bitrate=1118.5kbits/s speed=2.0x";
        let upd = parse_ffmpeg_progress_line(line, 30.0).expect("should parse");
        assert_eq!(upd.status, DownloadStatus::Downloading);
        assert!((upd.progress - 50.0).abs() < 0.1);
        assert_eq!(upd.downloaded_bytes, Some(2048 * 1024));
        assert_eq!(upd.speed.as_deref(), Some("2.0x"));
    }

    #[test]
    fn test_parse_aria2c_progress_lines() {
        let bracketed = "[#2089b0 45MiB/120MiB(37%) CN:16 DL:42MiB ETA:1s]";
        let upd = parse_aria2c_progress_line(bracketed).expect("should parse bracketed aria2c");
        assert_eq!(upd.status, DownloadStatus::Downloading);
        assert!((upd.progress - 37.0).abs() < 0.01);
        assert_eq!(upd.downloaded_bytes, Some(45 * 1024 * 1024));
        assert_eq!(upd.total_bytes, Some(120 * 1024 * 1024));
        assert_eq!(upd.speed.as_deref(), Some("42MiB/s"));
        assert_eq!(upd.eta, None);

        let parens = "(#1abc23 512.0KiB/2.0MiB (25%) CN:16 DL:12.5MiB)";
        let upd2 = parse_aria2c_progress_line(parens).expect("should parse parens aria2c");
        assert!((upd2.progress - 25.0).abs() < 0.01);
        assert_eq!(upd2.downloaded_bytes, Some(512 * 1024));
        assert_eq!(upd2.total_bytes, Some(2 * 1024 * 1024));
        assert_eq!(upd2.speed.as_deref(), Some("12.5MiB/s"));
    }

    #[test]
    fn test_github_repo_normalization_and_semver_compare() {
        assert_eq!(normalize_github_repo(""), None);
        assert_eq!(
            normalize_github_repo("https://github.com/acme/yttcliper/"),
            Some("acme/yttcliper".to_string())
        );
        assert_eq!(
            normalize_github_repo("acme/yttcliper.git"),
            Some("acme/yttcliper".to_string())
        );
        assert!(is_newer_semver("0.3.0", "v0.3.1"));
        assert!(is_newer_semver("0.3.0", "0.4.0"));
        assert!(!is_newer_semver("0.3.0", "v0.3.0"));
        assert!(!is_newer_semver("0.3.1", "v0.3.0"));
    }
}
