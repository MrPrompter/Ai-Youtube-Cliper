use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter};

use crate::core::whisper_worker::{reset_ffmpeg_encoder_cache, resolve_project_root};
use crate::logger::AppLogger;
use crate::models::{apply_low_priority_no_window, CancellationToken};

const BTBN_FFMPEG_RELEASES_API: &str =
    "https://api.github.com/repos/BtbN/FFmpeg-Builds/releases/latest";
const YTDLP_DIRECT_URL: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const ARIA2_RELEASES_API: &str =
    "https://api.github.com/repos/aria2/aria2/releases/latest";
const SETUP_USER_AGENT: &str = "AIYouTubeCliper/0.3.0";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ToolsSetupProgressPayload {
    pub active: bool,
    pub current_tool: String,
    pub percent: f32,
    pub status: String,
}

struct SetupCoordinator {
    in_progress: Mutex<bool>,
    cvar: Condvar,
    status: Mutex<ToolsSetupProgressPayload>,
}

impl SetupCoordinator {
    fn new() -> Self {
        Self {
            in_progress: Mutex::new(false),
            cvar: Condvar::new(),
            status: Mutex::new(ToolsSetupProgressPayload::default()),
        }
    }
}

static BIN_DIR: OnceLock<PathBuf> = OnceLock::new();
static SETUP_COORDINATOR: OnceLock<SetupCoordinator> = OnceLock::new();

fn coordinator() -> &'static SetupCoordinator {
    SETUP_COORDINATOR.get_or_init(SetupCoordinator::new)
}

pub fn ffmpeg_exe_name() -> &'static str {
    if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    }
}

pub fn ffprobe_exe_name() -> &'static str {
    if cfg!(windows) {
        "ffprobe.exe"
    } else {
        "ffprobe"
    }
}

pub fn ytdlp_exe_name() -> &'static str {
    if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    }
}

pub fn aria2c_exe_name() -> &'static str {
    if cfg!(windows) {
        "aria2c.exe"
    } else {
        "aria2c"
    }
}

/// Tests whether `candidate` can be created and written to on this OS.
pub fn try_writable_dir(candidate: &Path) -> bool {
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

/// Resolves `<install_dir>/bin/` when writable, falling back to `app_data_dir()/bin/`.
pub fn resolve_bin_dir_with(exe_parent: Option<&Path>, app_data_dir: Option<&Path>) -> PathBuf {
    if let Some(parent) = exe_parent {
        let portable_bin = parent.join("bin");
        if try_writable_dir(&portable_bin) {
            return portable_bin;
        }
    }

    let fallback = app_data_dir
        .map(|d| d.join("bin"))
        .unwrap_or_else(|| resolve_project_root().join("bin"));
    let _ = std::fs::create_dir_all(&fallback);
    fallback
}

/// Initializes and caches the global portable `bin/` directory on app startup.
pub fn init_bin_dir(app_data_dir: Option<PathBuf>) -> PathBuf {
    BIN_DIR
        .get_or_init(|| {
            let exe_parent = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf));
            resolve_bin_dir_with(exe_parent.as_deref(), app_data_dir.as_deref())
        })
        .clone()
}

/// Returns the active portable `bin/` directory.
pub fn bin_dir() -> PathBuf {
    BIN_DIR
        .get_or_init(|| {
            let exe_parent = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf));
            resolve_bin_dir_with(exe_parent.as_deref(), None)
        })
        .clone()
}

/// Resolves a binary preferring `<bin_dir>/<exe_name>` first, then falling back to `PATH`.
pub fn resolve_tool_in(
    dir: &Path,
    path_env: Option<&OsStr>,
    exe_name: &str,
) -> Option<PathBuf> {
    let local = dir.join(exe_name);
    if local.exists() && local.is_file() {
        return Some(local);
    }

    if let Some(raw_path) = path_env {
        for entry in std::env::split_paths(raw_path) {
            let candidate = entry.join(exe_name);
            if candidate.exists() && candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

pub fn resolve_ffmpeg() -> Option<PathBuf> {
    let dir = bin_dir();
    let path_env = std::env::var_os("PATH");
    resolve_tool_in(&dir, path_env.as_deref(), ffmpeg_exe_name())
}

pub fn resolve_ffprobe() -> Option<PathBuf> {
    let dir = bin_dir();
    let path_env = std::env::var_os("PATH");
    resolve_tool_in(&dir, path_env.as_deref(), ffprobe_exe_name())
}

pub fn resolve_ytdlp() -> Option<PathBuf> {
    let dir = bin_dir();
    let path_env = std::env::var_os("PATH");
    resolve_tool_in(&dir, path_env.as_deref(), ytdlp_exe_name())
}

pub fn resolve_aria2c() -> Option<PathBuf> {
    let dir = bin_dir();
    let path_env = std::env::var_os("PATH");
    resolve_tool_in(&dir, path_env.as_deref(), aria2c_exe_name())
}

/// Returns `<bin_dir>/yt-dlp.exe` if the portable standalone binary is installed in `bin/`.
pub fn portable_ytdlp_path() -> Option<PathBuf> {
    let candidate = bin_dir().join(ytdlp_exe_name());
    if candidate.exists() && candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

/// Builds a `PATH` value with `<bin_dir>` prepended so child processes automatically detect tools.
pub fn env_path_with_bin_dir_for(dir: &Path, existing: Option<&OsStr>) -> OsString {
    let mut paths: Vec<PathBuf> = vec![dir.to_path_buf()];
    if let Some(raw) = existing {
        for p in std::env::split_paths(raw) {
            if p != dir {
                paths.push(p);
            }
        }
    }
    std::env::join_paths(paths).unwrap_or_else(|_| dir.as_os_str().to_os_string())
}

pub fn env_path_with_bin_dir() -> OsString {
    let dir = bin_dir();
    let existing = std::env::var_os("PATH");
    env_path_with_bin_dir_for(&dir, existing.as_deref())
}

/// Prepends `<bin_dir>` to `PATH` on any spawned child `Command`.
pub fn apply_bin_env(cmd: &mut Command) {
    cmd.env("PATH", env_path_with_bin_dir());
}

pub fn ffmpeg_command() -> Command {
    let bin = resolve_ffmpeg().unwrap_or_else(|| PathBuf::from(ffmpeg_exe_name()));
    let mut cmd = Command::new(bin);
    apply_bin_env(&mut cmd);
    cmd
}

pub fn ffprobe_command() -> Command {
    let bin = resolve_ffprobe().unwrap_or_else(|| PathBuf::from(ffprobe_exe_name()));
    let mut cmd = Command::new(bin);
    apply_bin_env(&mut cmd);
    cmd
}

/// Creates a `yt-dlp` command using standalone `yt-dlp.exe` when present, falling back to `python -m yt_dlp`.
/// Returns `(command, using_standalone_binary)`.
pub fn ytdlp_command() -> (Command, bool) {
    if let Some(bin) = resolve_ytdlp() {
        let mut cmd = Command::new(bin);
        apply_bin_env(&mut cmd);
        (cmd, true)
    } else {
        let mut cmd = Command::new("python");
        cmd.args(["-m", "yt_dlp"]);
        apply_bin_env(&mut cmd);
        (cmd, false)
    }
}

pub fn is_setup_in_progress() -> bool {
    coordinator()
        .in_progress
        .lock()
        .map(|g| *g)
        .unwrap_or(false)
}

pub fn current_setup_status() -> ToolsSetupProgressPayload {
    coordinator()
        .status
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

/// Waits cleanly until initial background tool setup finishes (or until `cancel_token` is cancelled).
pub fn wait_for_setup(cancel_token: Option<&CancellationToken>) -> Result<(), String> {
    let coord = coordinator();
    let mut guard = coord.in_progress.lock().unwrap_or_else(|e| e.into_inner());
    while *guard {
        if cancel_token.is_some_and(|t| t.is_cancelled()) {
            return Err("Cancelled by user".to_string());
        }
        let (next_guard, _) = coord
            .cvar
            .wait_timeout(guard, Duration::from_millis(120))
            .unwrap_or_else(|e| e.into_inner());
        guard = next_guard;
    }
    Ok(())
}

fn set_setup_state(app: Option<&AppHandle>, payload: ToolsSetupProgressPayload, emit: bool) {
    if let Ok(mut st) = coordinator().status.lock() {
        *st = payload.clone();
    }
    if emit {
        if let Some(handle) = app {
            let _ = handle.emit("tools-setup-progress", payload);
        }
    }
}

fn mark_finished(app: Option<&AppHandle>, emit: bool) {
    set_setup_state(
        app,
        ToolsSetupProgressPayload {
            active: false,
            current_tool: String::new(),
            percent: 100.0,
            status: "Ready".to_string(),
        },
        emit,
    );
    let coord = coordinator();
    if let Ok(mut guard) = coord.in_progress.lock() {
        *guard = false;
    }
    coord.cvar.notify_all();
}

/// Checks if any of `ffmpeg`, `ffprobe`, `yt-dlp`, or `aria2c` are missing from `<bin_dir>` and `PATH`.
/// If all 4 are present, does nothing (zero UI noise, zero network calls).
/// Otherwise spawns a non-blocking background installer thread.
pub fn start_background_tool_setup(app: AppHandle) {
    {
        let coord = coordinator();
        let mut guard = coord.in_progress.lock().unwrap_or_else(|e| e.into_inner());
        if *guard {
            return;
        }
        *guard = true;
    }

    thread::spawn(move || {
        let dir = bin_dir();
        let missing_ffmpeg = resolve_ffmpeg().is_none();
        let missing_ffprobe = resolve_ffprobe().is_none();
        let missing_ytdlp = resolve_ytdlp().is_none();
        let missing_aria2c = resolve_aria2c().is_none();

        if !missing_ffmpeg && !missing_ffprobe && !missing_ytdlp && !missing_aria2c {
            mark_finished(None, false);
            return;
        }

        if !try_writable_dir(&dir) {
            AppLogger::warn(format!(
                "Tool setup skipped: portable bin directory is not writable ({})",
                dir.display()
            ));
            mark_finished(None, false);
            return;
        }

        cleanup_stale_part_files(&dir);

        let mut missing_labels: Vec<&str> = Vec::new();
        if missing_ffmpeg {
            missing_labels.push("ffmpeg.exe");
        }
        if missing_ffprobe {
            missing_labels.push("ffprobe.exe");
        }
        if missing_ytdlp {
            missing_labels.push("yt-dlp.exe");
        }
        if missing_aria2c {
            missing_labels.push("aria2c.exe");
        }

        AppLogger::info(format!(
            "Auto-installing missing media tools ({}) into {}",
            missing_labels.join(", "),
            dir.display()
        ));

        let agent = build_http_agent();

        // 1. FFmpeg & FFprobe (single BtbN LGPL ZIP archive)
        if missing_ffmpeg || missing_ffprobe {
            let label = match (missing_ffmpeg, missing_ffprobe) {
                (true, true) => "FFmpeg & FFprobe",
                (true, false) => "FFmpeg",
                (false, true) => "FFprobe",
                _ => "FFmpeg",
            };
            if let Err(err) = install_ffmpeg_bundle(
                &agent,
                &app,
                &dir,
                missing_ffmpeg,
                missing_ffprobe,
            ) {
                AppLogger::warn(format!("Auto-setup for {} failed: {}", label, err));
            } else {
                reset_ffmpeg_encoder_cache();
            }
        }

        // 2. yt-dlp.exe
        if missing_ytdlp {
            if let Err(err) = install_ytdlp(&agent, &app, &dir) {
                AppLogger::warn(format!("Auto-setup for yt-dlp failed: {}", err));
            }
        }

        // 3. aria2c.exe
        if missing_aria2c {
            if let Err(err) = install_aria2c(&agent, &app, &dir) {
                AppLogger::warn(format!("Auto-setup for aria2c failed: {}", err));
            }
        }

        mark_finished(Some(&app), true);
        AppLogger::info("Background media tool setup finished.");
    });
}

fn build_http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .user_agent(SETUP_USER_AGENT)
        .build()
}

fn cleanup_stale_part_files(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    if name.ends_with(".part") {
                        let _ = std::fs::remove_file(&p);
                    }
                }
            }
        }
    }
}

/// Selects the BtbN FFmpeg `win64-lgpl.zip` release asset (non-shared).
pub fn select_btbn_ffmpeg_asset(assets: &[Value]) -> Option<(String, String)> {
    let mut fallback: Option<(String, String)> = None;
    for asset in assets {
        let name = asset["name"].as_str()?.trim();
        let lower = name.to_ascii_lowercase();
        let url = asset["browser_download_url"].as_str()?.trim();
        if url.is_empty() {
            continue;
        }
        if lower.ends_with("win64-lgpl.zip") && !lower.contains("shared") {
            if lower.contains("master-latest") {
                return Some((name.to_string(), url.to_string()));
            }
            if fallback.is_none() {
                fallback = Some((name.to_string(), url.to_string()));
            }
        }
    }
    fallback
}

/// Selects the aria2 `win-64bit-build1.zip` release asset.
pub fn select_aria2_asset(assets: &[Value]) -> Option<(String, String)> {
    let mut fallback: Option<(String, String)> = None;
    for asset in assets {
        let name = asset["name"].as_str()?.trim();
        let lower = name.to_ascii_lowercase();
        let url = asset["browser_download_url"].as_str()?.trim();
        if url.is_empty() {
            continue;
        }
        if lower.ends_with("win-64bit-build1.zip") {
            return Some((name.to_string(), url.to_string()));
        }
        if fallback.is_none() && lower.contains("win-64bit") && lower.ends_with(".zip") {
            fallback = Some((name.to_string(), url.to_string()));
        }
    }
    fallback
}

fn fetch_github_release_assets(agent: &ureq::Agent, api_url: &str) -> Result<Vec<Value>, String> {
    let resp = agent
        .get(api_url)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", SETUP_USER_AGENT)
        .call()
        .map_err(|e| format!("GitHub API request failed ({}): {}", api_url, e))?;

    let json: Value = resp
        .into_json()
        .map_err(|e| format!("Failed to parse GitHub API JSON: {}", e))?;
    let assets = json["assets"]
        .as_array()
        .cloned()
        .ok_or_else(|| "GitHub release JSON missing assets array".to_string())?;
    Ok(assets)
}

fn download_to_part<F>(
    agent: &ureq::Agent,
    url: &str,
    part_path: &Path,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(u64, Option<u64>),
{
    if let Some(parent) = part_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create bin directory: {}", e))?;
    }

    let resp = agent
        .get(url)
        .set("User-Agent", SETUP_USER_AGENT)
        .call()
        .map_err(|e| format!("HTTP download failed ({}): {}", url, e))?;

    let total_bytes = resp
        .header("Content-Length")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&n| n > 0);

    let mut reader = resp.into_reader();
    let mut out_file = File::create(part_path)
        .map_err(|e| format!("Failed to create {}: {}", part_path.display(), e))?;

    let mut buf = vec![0u8; 64 * 1024];
    let mut downloaded: u64 = 0;
    on_progress(0, total_bytes);

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Network read error while downloading: {}", e))?;
        if n == 0 {
            break;
        }
        out_file
            .write_all(&buf[..n])
            .map_err(|e| format!("Disk write error: {}", e))?;
        downloaded += n as u64;
        on_progress(downloaded, total_bytes);
    }

    out_file
        .flush()
        .map_err(|e| format!("Failed to flush downloaded file: {}", e))?;
    Ok(())
}

fn emit_throttled_progress(
    app: &AppHandle,
    tool: &str,
    pct: f32,
    status: &str,
    last_emit_at: &mut Instant,
    last_emit_pct: &mut f32,
    force: bool,
) {
    let clamped = pct.clamp(0.0, 100.0);
    if !force
        && (clamped - *last_emit_pct).abs() < 1.0
        && last_emit_at.elapsed() < Duration::from_millis(120)
    {
        return;
    }
    *last_emit_at = Instant::now();
    *last_emit_pct = clamped;
    set_setup_state(
        Some(app),
        ToolsSetupProgressPayload {
            active: true,
            current_tool: tool.to_string(),
            percent: clamped,
            status: status.to_string(),
        },
        true,
    );
}

/// Runs `<bin> <version_arg>` with `CREATE_NO_WINDOW` to verify the downloaded executable is valid.
pub fn verify_binary_version(bin_path: &Path, version_arg: &str) -> Result<String, String> {
    let mut cmd = Command::new(bin_path);
    cmd.arg(version_arg)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    apply_low_priority_no_window(&mut cmd);

    let out = cmd.output().map_err(|e| {
        format!(
            "Failed to execute {} {}: {}",
            bin_path.display(),
            version_arg,
            e
        )
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "Binary verification failed ({} {} exited with {}): {}",
            bin_path.display(),
            version_arg,
            out.status,
            stderr.trim()
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let first_line = stdout
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("verified")
        .trim()
        .to_string();
    Ok(first_line)
}

fn promote_part_to_final(part_path: &Path, final_path: &Path) -> Result<(), String> {
    if final_path.exists() {
        let _ = std::fs::remove_file(final_path);
    }
    std::fs::rename(part_path, final_path).map_err(|e| {
        format!(
            "Failed to rename {} to {}: {}",
            part_path.display(),
            final_path.display(),
            e
        )
    })
}

fn extract_matching_binaries_from_zip(
    zip_path: &Path,
    targets: &[(&str, PathBuf)],
) -> Result<(), String> {
    let file = File::open(zip_path)
        .map_err(|e| format!("Failed to open archive {}: {}", zip_path.display(), e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Invalid ZIP archive {}: {}", zip_path.display(), e))?;

    let mut extracted = vec![false; targets.len()];

    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("Failed reading ZIP entry #{}: {}", idx, e))?;
        if entry.is_dir() {
            continue;
        }
        let base_name = entry
            .name()
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("")
            .trim()
            .to_string();

        for (t_idx, (wanted_name, dest_part)) in targets.iter().enumerate() {
            if !extracted[t_idx] && base_name.eq_ignore_ascii_case(wanted_name) {
                let mut out = File::create(dest_part).map_err(|e| {
                    format!("Failed to create {}: {}", dest_part.display(), e)
                })?;
                std::io::copy(&mut entry, &mut out).map_err(|e| {
                    format!("Failed extracting {} from ZIP: {}", wanted_name, e)
                })?;
                out.flush()
                    .map_err(|e| format!("Failed flushing {}: {}", dest_part.display(), e))?;
                extracted[t_idx] = true;
                break;
            }
        }

        if extracted.iter().all(|&ok| ok) {
            break;
        }
    }

    for (t_idx, (wanted_name, _)) in targets.iter().enumerate() {
        if !extracted[t_idx] {
            return Err(format!(
                "Expected '{}' was not found inside archive {}",
                wanted_name,
                zip_path.display()
            ));
        }
    }

    Ok(())
}

fn install_ffmpeg_bundle(
    agent: &ureq::Agent,
    app: &AppHandle,
    dir: &Path,
    need_ffmpeg: bool,
    need_ffprobe: bool,
) -> Result<(), String> {
    let mut last_at = Instant::now();
    let mut last_pct = -1.0f32;
    emit_throttled_progress(
        app,
        "FFmpeg",
        0.0,
        "Fetching FFmpeg release...",
        &mut last_at,
        &mut last_pct,
        true,
    );

    let assets = fetch_github_release_assets(agent, BTBN_FFMPEG_RELEASES_API)?;
    let (asset_name, download_url) = select_btbn_ffmpeg_asset(&assets)
        .ok_or_else(|| "No win64-lgpl.zip asset found in BtbN/FFmpeg-Builds".to_string())?;

    AppLogger::info(format!("Downloading FFmpeg bundle: {}", asset_name));

    let zip_part = dir.join("ffmpeg-bundle.zip.part");
    let ffmpeg_part = dir.join(format!("{}.part", ffmpeg_exe_name()));
    let ffprobe_part = dir.join(format!("{}.part", ffprobe_exe_name()));

    let res = (|| -> Result<(), String> {
        download_to_part(agent, &download_url, &zip_part, |dl, total| {
            let pct = total
                .map(|t| (dl as f64 / t as f64) as f32 * 90.0)
                .unwrap_or(0.0);
            emit_throttled_progress(
                app,
                "FFmpeg",
                pct,
                "Downloading FFmpeg...",
                &mut last_at,
                &mut last_pct,
                false,
            );
        })?;

        emit_throttled_progress(
            app,
            "FFmpeg",
            92.0,
            "Extracting FFmpeg...",
            &mut last_at,
            &mut last_pct,
            true,
        );

        let mut targets: Vec<(&str, PathBuf)> = Vec::new();
        if need_ffmpeg {
            targets.push(("ffmpeg.exe", ffmpeg_part.clone()));
        }
        if need_ffprobe {
            targets.push(("ffprobe.exe", ffprobe_part.clone()));
        }
        extract_matching_binaries_from_zip(&zip_part, &targets)?;

        emit_throttled_progress(
            app,
            "FFmpeg",
            96.0,
            "Verifying FFmpeg...",
            &mut last_at,
            &mut last_pct,
            true,
        );

        if need_ffmpeg {
            let ver = verify_binary_version(&ffmpeg_part, "-version")?;
            promote_part_to_final(&ffmpeg_part, &dir.join(ffmpeg_exe_name()))?;
            AppLogger::info(format!("Installed portable ffmpeg.exe ({})", ver));
        }
        if need_ffprobe {
            let ver = verify_binary_version(&ffprobe_part, "-version")?;
            promote_part_to_final(&ffprobe_part, &dir.join(ffprobe_exe_name()))?;
            AppLogger::info(format!("Installed portable ffprobe.exe ({})", ver));
        }

        emit_throttled_progress(
            app,
            "FFmpeg",
            100.0,
            "FFmpeg ready",
            &mut last_at,
            &mut last_pct,
            true,
        );
        Ok(())
    })();

    let _ = std::fs::remove_file(&zip_part);
    if res.is_err() {
        let _ = std::fs::remove_file(&ffmpeg_part);
        let _ = std::fs::remove_file(&ffprobe_part);
    }
    res
}

fn install_ytdlp(agent: &ureq::Agent, app: &AppHandle, dir: &Path) -> Result<(), String> {
    let mut last_at = Instant::now();
    let mut last_pct = -1.0f32;
    emit_throttled_progress(
        app,
        "yt-dlp",
        0.0,
        "Downloading yt-dlp...",
        &mut last_at,
        &mut last_pct,
        true,
    );
    AppLogger::info("Downloading standalone yt-dlp.exe...");

    let part_path = dir.join(format!("{}.part", ytdlp_exe_name()));
    let final_path = dir.join(ytdlp_exe_name());

    let res = (|| -> Result<(), String> {
        download_to_part(agent, YTDLP_DIRECT_URL, &part_path, |dl, total| {
            let pct = total
                .map(|t| (dl as f64 / t as f64) as f32 * 94.0)
                .unwrap_or(0.0);
            emit_throttled_progress(
                app,
                "yt-dlp",
                pct,
                "Downloading yt-dlp...",
                &mut last_at,
                &mut last_pct,
                false,
            );
        })?;

        emit_throttled_progress(
            app,
            "yt-dlp",
            96.0,
            "Verifying yt-dlp...",
            &mut last_at,
            &mut last_pct,
            true,
        );

        let ver = verify_binary_version(&part_path, "--version")?;
        promote_part_to_final(&part_path, &final_path)?;
        AppLogger::info(format!("Installed portable yt-dlp.exe ({})", ver));

        emit_throttled_progress(
            app,
            "yt-dlp",
            100.0,
            "yt-dlp ready",
            &mut last_at,
            &mut last_pct,
            true,
        );
        Ok(())
    })();

    if res.is_err() {
        let _ = std::fs::remove_file(&part_path);
    }
    res
}

fn install_aria2c(agent: &ureq::Agent, app: &AppHandle, dir: &Path) -> Result<(), String> {
    let mut last_at = Instant::now();
    let mut last_pct = -1.0f32;
    emit_throttled_progress(
        app,
        "aria2c",
        0.0,
        "Fetching aria2c release...",
        &mut last_at,
        &mut last_pct,
        true,
    );

    let assets = fetch_github_release_assets(agent, ARIA2_RELEASES_API)?;
    let (asset_name, download_url) = select_aria2_asset(&assets)
        .ok_or_else(|| "No win-64bit-build1.zip asset found in aria2/aria2".to_string())?;

    AppLogger::info(format!("Downloading aria2c bundle: {}", asset_name));

    let zip_part = dir.join("aria2-bundle.zip.part");
    let aria_part = dir.join(format!("{}.part", aria2c_exe_name()));
    let final_path = dir.join(aria2c_exe_name());

    let res = (|| -> Result<(), String> {
        download_to_part(agent, &download_url, &zip_part, |dl, total| {
            let pct = total
                .map(|t| (dl as f64 / t as f64) as f32 * 90.0)
                .unwrap_or(0.0);
            emit_throttled_progress(
                app,
                "aria2c",
                pct,
                "Downloading aria2c...",
                &mut last_at,
                &mut last_pct,
                false,
            );
        })?;

        emit_throttled_progress(
            app,
            "aria2c",
            93.0,
            "Extracting aria2c...",
            &mut last_at,
            &mut last_pct,
            true,
        );

        extract_matching_binaries_from_zip(&zip_part, &[("aria2c.exe", aria_part.clone())])?;

        emit_throttled_progress(
            app,
            "aria2c",
            96.0,
            "Verifying aria2c...",
            &mut last_at,
            &mut last_pct,
            true,
        );

        let ver = verify_binary_version(&aria_part, "--version")?;
        promote_part_to_final(&aria_part, &final_path)?;
        AppLogger::info(format!("Installed portable aria2c.exe ({})", ver));

        emit_throttled_progress(
            app,
            "aria2c",
            100.0,
            "aria2c ready",
            &mut last_at,
            &mut last_pct,
            true,
        );
        Ok(())
    })();

    let _ = std::fs::remove_file(&zip_part);
    if res.is_err() {
        let _ = std::fs::remove_file(&aria_part);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_select_btbn_ffmpeg_asset_prefers_non_shared_win64_lgpl() {
        let assets = vec![
            json!({
                "name": "ffmpeg-master-latest-win64-lgpl-shared.zip",
                "browser_download_url": "https://example.com/shared.zip"
            }),
            json!({
                "name": "ffmpeg-master-latest-win64-gpl.zip",
                "browser_download_url": "https://example.com/gpl.zip"
            }),
            json!({
                "name": "ffmpeg-n7.1-latest-win64-lgpl.zip",
                "browser_download_url": "https://example.com/n71-lgpl.zip"
            }),
            json!({
                "name": "ffmpeg-master-latest-win64-lgpl.zip",
                "browser_download_url": "https://example.com/master-lgpl.zip"
            }),
        ];
        let (name, url) = select_btbn_ffmpeg_asset(&assets).expect("should select lgpl zip");
        assert_eq!(name, "ffmpeg-master-latest-win64-lgpl.zip");
        assert_eq!(url, "https://example.com/master-lgpl.zip");
    }

    #[test]
    fn test_select_aria2_asset_prefers_win64_build1() {
        let assets = vec![
            json!({
                "name": "aria2-1.37.0-win-32bit-build1.zip",
                "browser_download_url": "https://example.com/32.zip"
            }),
            json!({
                "name": "aria2-1.37.0-win-64bit-build1.zip",
                "browser_download_url": "https://example.com/64.zip"
            }),
        ];
        let (name, url) = select_aria2_asset(&assets).expect("should select win64 aria2");
        assert_eq!(name, "aria2-1.37.0-win-64bit-build1.zip");
        assert_eq!(url, "https://example.com/64.zip");
    }

    #[test]
    fn test_resolve_tool_prefers_bin_dir_over_path() {
        let tmp = std::env::temp_dir().join(format!("ytt_bin_res_{}", std::process::id()));
        let bin = tmp.join("bin");
        let sys = tmp.join("sys");
        let _ = std::fs::create_dir_all(&bin);
        let _ = std::fs::create_dir_all(&sys);

        let bin_tool = bin.join("ffmpeg.exe");
        let sys_tool = sys.join("ffmpeg.exe");
        std::fs::write(&sys_tool, b"sys").unwrap();

        let path_os = std::env::join_paths([&sys]).unwrap();
        assert_eq!(
            resolve_tool_in(&bin, Some(&path_os), "ffmpeg.exe"),
            Some(sys_tool.clone())
        );

        std::fs::write(&bin_tool, b"bin").unwrap();
        assert_eq!(
            resolve_tool_in(&bin, Some(&path_os), "ffmpeg.exe"),
            Some(bin_tool)
        );

        let joined = env_path_with_bin_dir_for(&bin, Some(&path_os));
        let split: Vec<PathBuf> = std::env::split_paths(&joined).collect();
        assert_eq!(split[0], bin);
        assert_eq!(split[1], sys);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_extract_matching_binaries_from_zip_nested_paths() {
        let tmp = std::env::temp_dir().join(format!("ytt_zip_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let zip_path = tmp.join("bundle.zip");

        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("ffmpeg-master-win64-lgpl/bin/ffmpeg.exe", opts)
                .unwrap();
            zw.write_all(b"dummy-ffmpeg").unwrap();
            zw.start_file("ffmpeg-master-win64-lgpl/bin/ffprobe.exe", opts)
                .unwrap();
            zw.write_all(b"dummy-ffprobe").unwrap();
            zw.start_file("ffmpeg-master-win64-lgpl/LICENSE.txt", opts)
                .unwrap();
            zw.write_all(b"license").unwrap();
            zw.finish().unwrap();
        }

        let out_ff = tmp.join("ffmpeg.exe.part");
        let out_fp = tmp.join("ffprobe.exe.part");
        extract_matching_binaries_from_zip(
            &zip_path,
            &[("ffmpeg.exe", out_ff.clone()), ("ffprobe.exe", out_fp.clone())],
        )
        .expect("should extract nested binaries");

        assert_eq!(std::fs::read(&out_ff).unwrap(), b"dummy-ffmpeg");
        assert_eq!(std::fs::read(&out_fp).unwrap(), b"dummy-ffprobe");
        assert!(!tmp.join("LICENSE.txt").exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
