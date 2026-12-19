use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::Local;
use sha2::{Digest, Sha256};

static INDEX_LOCK: Mutex<()> = Mutex::new(());

const SESSION_AUDIO_EXTS: &[&str] = &["m4a", "webm", "mp3", "opus", "ogg", "aac", "wav", "flac"];

pub fn find_session_audio_file(session_dir: &Path) -> Option<PathBuf> {
    for ext in SESSION_AUDIO_EXTS {
        let candidate = session_dir.join(format!("audio.{}", ext));
        if candidate.exists() && candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim().to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

pub fn sanitize_session_folder_name(raw_title: &str, fallback_id: &str) -> String {
    let replaced: String = raw_title
        .chars()
        .map(|c| {
            if c.is_control()
                || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            {
                ' '
            } else {
                c
            }
        })
        .collect();

    let collapsed = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(|c: char| c == ' ' || c == '.');

    let mut capped = String::new();
    for ch in trimmed.chars().take(80) {
        capped.push(ch);
    }
    let clean = capped.trim_matches(|c: char| c == ' ' || c == '.').to_string();

    if clean.is_empty() || clean == "." || clean == ".." || is_windows_reserved_name(&clean) {
        fallback_id.to_string()
    } else {
        clean
    }
}

pub fn validate_session_id(id: &str) -> Result<&str, String> {
    let trimmed = id.trim();
    let has_forbidden = trimmed.chars().any(|c| {
        c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
    });
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains("..")
        || trimmed.ends_with('.')
        || Path::new(trimmed).is_absolute()
        || has_forbidden
    {
        return Err(format!("Invalid library session id: '{}'", id));
    }
    Ok(trimmed)
}

use crate::core::exporter::Exporter;
use crate::logger::AppLogger;
use crate::models::{
    AudioPeak, ClipCandidate, LibraryMeta, LibraryOverview, LibraryTranscriptData,
    ProcessingTiming, SavedCustomClip, Segment,
};

const CUSTOM_CLIPS_FILE: &str = "custom_clips.json";

pub fn extract_youtube_video_id(raw_url: &str) -> Option<String> {
    let trimmed = raw_url.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return None;
    }

    // Parse host + path + query cleanly without external url crate
    let after_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);
    let (host_port, path_query) = after_scheme
        .split_once('/')
        .map(|(h, pq)| (h, pq))
        .unwrap_or((after_scheme, ""));
    let host = host_port.split(':').next().unwrap_or("").to_lowercase();

    let (path_only, query_only) = path_query
        .split_once('?')
        .map(|(p, q)| (p, q))
        .unwrap_or((path_query, ""));
    let path_clean = path_only.split('#').next().unwrap_or("");

    if host.contains("youtu.be") {
        let seg = path_clean.split('/').find(|s| !s.is_empty())?;
        return sanitize_yt_id(seg);
    }

    if host.contains("youtube.com") {
        for pair in query_only.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == "v" && !v.is_empty() {
                    let clean = v.split('#').next().unwrap_or(v);
                    return sanitize_yt_id(clean);
                }
            }
        }
        let parts: Vec<&str> = path_clean.split('/').filter(|s| !s.is_empty()).collect();
        if parts.len() >= 2 && matches!(parts[0], "live" | "shorts" | "embed" | "v") {
            return sanitize_yt_id(parts[1]);
        }
    }

    None
}

fn sanitize_yt_id(raw: &str) -> Option<String> {
    let clean: String = raw
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if clean.len() >= 6 {
        Some(clean)
    } else {
        None
    }
}

fn sha256_hex_bytes(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{:02x}", b)).collect()
}

fn sha256_file_prefix(path: &Path) -> Result<String, String> {
    let mut file = File::open(path)
        .map_err(|e| format!("Failed to open file for SHA-256 hashing: {}", e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed to read file for SHA-256 hashing: {}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{:02x}", b)).collect();
    Ok(hex[..16].to_string())
}

pub enum SourceIdentity {
    YouTube { id: String, video_id: String, url: String },
    GenericUrl { id: String, url: String },
    LocalFile { id: String, path: PathBuf },
}

pub fn resolve_source_identity(url_or_path: &str) -> Result<SourceIdentity, String> {
    let trimmed = url_or_path.trim();
    if let Some(video_id) = extract_youtube_video_id(trimmed) {
        return Ok(SourceIdentity::YouTube {
            id: format!("yt_{}", video_id),
            video_id,
            url: trimmed.to_string(),
        });
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let hex = sha256_hex_bytes(trimmed.as_bytes());
        return Ok(SourceIdentity::GenericUrl {
            id: format!("url_{}", &hex[..16]),
            url: trimmed.to_string(),
        });
    }

    let p = PathBuf::from(trimmed);
    if p.exists() && p.is_file() {
        let hash = sha256_file_prefix(&p)?;
        return Ok(SourceIdentity::LocalFile {
            id: format!("file_{}", hash),
            path: p,
        });
    }

    let hex = sha256_hex_bytes(trimmed.as_bytes());
    Ok(SourceIdentity::GenericUrl {
        id: format!("src_{}", &hex[..16]),
        url: trimmed.to_string(),
    })
}

fn index_path(library_root: &Path) -> PathBuf {
    library_root.join("index.json")
}

fn read_index(library_root: &Path) -> Vec<LibraryMeta> {
    let idx = index_path(library_root);
    let Ok(content) = std::fs::read_to_string(&idx) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<LibraryMeta>>(&content).unwrap_or_default()
}

fn write_index(library_root: &Path, entries: &[LibraryMeta]) -> Result<(), String> {
    std::fs::create_dir_all(library_root)
        .map_err(|e| format!("Failed to create library folder: {}", e))?;
    let json = serde_json::to_string_pretty(entries)
        .map_err(|e| format!("Failed to serialize library index: {}", e))?;
    std::fs::write(index_path(library_root), json)
        .map_err(|e| format!("Failed to write library index: {}", e))
}

/// Checks if a normalized source key or video ID already exists in `library/index.json` with a saved transcript.
pub fn find_existing_session(
    library_root: &Path,
    url_or_path: &str,
) -> Option<(LibraryMeta, LibraryTranscriptData, Option<PathBuf>, Vec<SavedCustomClip>)> {
    let ident = resolve_source_identity(url_or_path).ok()?;
    let (target_source_key, target_video_id) = match &ident {
        SourceIdentity::YouTube { id, video_id, .. } => (id.clone(), Some(video_id.clone())),
        SourceIdentity::GenericUrl { id, .. } => (id.clone(), None),
        SourceIdentity::LocalFile { id, .. } => (id.clone(), None),
    };

    let entries = read_index(library_root);
    if let Some(matched) = entries.iter().find(|e| {
        e.source_key.as_deref() == Some(target_source_key.as_str())
            || (target_video_id.is_some() && e.video_id == target_video_id)
            || e.id == target_source_key
    }) {
        if let Ok(loaded) = load_session_by_id(library_root, &matched.id) {
            return Some(loaded);
        }
    }

    if library_root
        .join(&target_source_key)
        .join("transcript.json")
        .exists()
    {
        return load_session_by_id(library_root, &target_source_key).ok();
    }

    None
}

fn store_native_audio_copy(src_audio: &Path, session_dir: &Path) -> Result<PathBuf, String> {
    let ext = src_audio
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| SESSION_AUDIO_EXTS.contains(&s.as_str()))
        .unwrap_or_else(|| "m4a".to_string());

    let target = session_dir.join(format!("audio.{}", ext));

    // Remove any older audio.* files with different extensions in this session dir
    for old_ext in SESSION_AUDIO_EXTS {
        let old = session_dir.join(format!("audio.{}", old_ext));
        if old != target && old.exists() {
            let _ = std::fs::remove_file(&old);
        }
    }

    if src_audio != target {
        std::fs::copy(src_audio, &target)
            .map_err(|e| format!("Failed to store {} in library: {}", target.display(), e))?;
    }
    Ok(target)
}

pub fn resolve_voiceprints_dir(library_root: &Path) -> PathBuf {
    library_root.join("voiceprints")
}

#[allow(clippy::too_many_arguments)]
pub fn save_session(
    library_root: &Path,
    url_or_path: &str,
    title: &str,
    src_audio_path: &Path,
    channel_id: Option<String>,
    detected_language: Option<String>,
    selected_language: Option<String>,
    total_duration: f64,
    segments: &[Segment],
    peaks: &[AudioPeak],
    clips: &[ClipCandidate],
    timing: ProcessingTiming,
) -> Result<(LibraryMeta, PathBuf), String> {
    let ident = resolve_source_identity(url_or_path)?;
    let (source_key, source_kind, source_url, video_id, local_file_path) = match ident {
        SourceIdentity::YouTube { id, video_id, url } => (
            id,
            "youtube".to_string(),
            Some(url),
            Some(video_id),
            None,
        ),
        SourceIdentity::GenericUrl { id, url } => (id, "url".to_string(), Some(url), None, None),
        SourceIdentity::LocalFile { id, path } => (
            id,
            "local".to_string(),
            None,
            None,
            Some(path.to_string_lossy().to_string()),
        ),
    };

    let id = {
        let _guard = INDEX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let entries = read_index(library_root);
        if let Some(existing) = entries.iter().find(|e| {
            e.source_key.as_deref() == Some(source_key.as_str())
                || (video_id.is_some() && e.video_id == video_id)
                || e.id == source_key
        }) {
            existing.id.clone()
        } else {
            let base = sanitize_session_folder_name(title, &source_key);
            let is_taken = |cand: &str| -> bool {
                entries.iter().any(|e| e.id.eq_ignore_ascii_case(cand))
                    || library_root.join(cand).exists()
            };
            if !is_taken(&base) {
                base
            } else {
                let mut n = 2usize;
                loop {
                    let candidate = format!("{} ({})", base, n);
                    if !is_taken(&candidate) {
                        break candidate;
                    }
                    n += 1;
                }
            }
        }
    };

    let session_dir = library_root.join(&id);
    std::fs::create_dir_all(&session_dir)
        .map_err(|e| format!("Failed to create library session dir: {}", e))?;

    let stored_audio_path = if src_audio_path.exists() {
        store_native_audio_copy(src_audio_path, &session_dir)?
    } else {
        session_dir.join("audio.m4a")
    };

    let transcript_data = LibraryTranscriptData {
        detected_language: detected_language.clone(),
        total_duration,
        segments: segments.to_vec(),
        peaks: peaks.to_vec(),
        clips: clips.to_vec(),
    };
    let transcript_json_path = session_dir.join("transcript.json");
    let json_bytes = serde_json::to_vec_pretty(&transcript_data)
        .map_err(|e| format!("Failed to serialize transcript.json: {}", e))?;
    std::fs::write(&transcript_json_path, &json_bytes)
        .map_err(|e| format!("Failed to write transcript.json: {}", e))?;

    let plain_txt = Exporter::transcript_to_txt(segments, peaks, true, true);
    let transcript_txt_path = session_dir.join("transcript.txt");
    std::fs::write(&transcript_txt_path, plain_txt.as_bytes())
        .map_err(|e| format!("Failed to write transcript.txt: {}", e))?;

    let audio_size_bytes = std::fs::metadata(&stored_audio_path).map(|m| m.len()).unwrap_or(0);
    let txt_size_bytes = std::fs::metadata(&transcript_txt_path)
        .map(|m| m.len())
        .unwrap_or(0);
    let json_size_bytes = std::fs::metadata(&transcript_json_path)
        .map(|m| m.len())
        .unwrap_or(0);

    let thumb_path = if session_dir.join("thumbnail.jpg").exists() {
        Some("thumbnail.jpg".to_string())
    } else {
        None
    };

    let meta = LibraryMeta {
        id: id.clone(),
        title: title.to_string(),
        source_kind,
        source_url,
        video_id,
        source_key: Some(source_key),
        channel_id,
        local_file_path,
        created_at: Local::now().format("%Y-%m-%d %H:%M").to_string(),
        total_duration,
        detected_language,
        selected_language,
        segments_count: segments.len(),
        peaks_count: peaks.len(),
        clips_count: clips.len(),
        has_audio: stored_audio_path.exists(),
        has_transcript: true,
        audio_size_bytes,
        transcript_size_bytes: txt_size_bytes + json_size_bytes,
        thumbnail_path: thumb_path,
        thumbnail_url: None,
        timing,
    };

    let meta_path = session_dir.join("meta.json");
    let meta_json = serde_json::to_string_pretty(&meta)
        .map_err(|e| format!("Failed to serialize meta.json: {}", e))?;
    std::fs::write(&meta_path, meta_json)
        .map_err(|e| format!("Failed to write meta.json: {}", e))?;

    {
        let _guard = INDEX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = read_index(library_root);
        entries.retain(|e| e.id != id);
        entries.insert(0, meta.clone());
        write_index(library_root, &entries)?;
    }

    AppLogger::info(format!("Saved session '{}' into local library ({}).", title, id));
    Ok((meta, stored_audio_path))
}

pub fn update_session_thumbnail(
    library_root: &Path,
    id: &str,
    filename: &str,
) -> Result<(), String> {
    let id = validate_session_id(id)?;
    let dir = library_root.join(id);
    let meta_path = dir.join("meta.json");
    if let Ok(meta_str) = std::fs::read_to_string(&meta_path) {
        if let Ok(mut meta) = serde_json::from_str::<LibraryMeta>(&meta_str) {
            meta.thumbnail_path = Some(filename.to_string());
            if let Ok(updated) = serde_json::to_string_pretty(&meta) {
                let _ = std::fs::write(&meta_path, updated);
            }
        }
    }

    let _guard = INDEX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = read_index(library_root);
    for entry in &mut entries {
        if entry.id == id {
            entry.thumbnail_path = Some(filename.to_string());
        }
    }
    write_index(library_root, &entries)?;
    Ok(())
}

pub fn update_session_clips(
    library_root: &Path,
    id: &str,
    clips: &[ClipCandidate],
) -> Result<(), String> {
    let id = validate_session_id(id)?;
    let dir = library_root.join(id);
    let transcript_path = dir.join("transcript.json");
    if !transcript_path.exists() {
        return Err(format!("Transcript not found for session {}", id));
    }

    let transcript_str = std::fs::read_to_string(&transcript_path)
        .map_err(|e| format!("Failed to read transcript.json: {}", e))?;
    let mut transcript_data: LibraryTranscriptData = serde_json::from_str(&transcript_str)
        .map_err(|e| format!("Failed to parse transcript.json: {}", e))?;
    transcript_data.clips = clips.to_vec();

    let updated_transcript = serde_json::to_vec_pretty(&transcript_data)
        .map_err(|e| format!("Failed to serialize updated transcript.json: {}", e))?;
    std::fs::write(&transcript_path, &updated_transcript)
        .map_err(|e| format!("Failed to write updated transcript.json: {}", e))?;

    let meta_path = dir.join("meta.json");
    if let Ok(meta_str) = std::fs::read_to_string(&meta_path) {
        if let Ok(mut meta) = serde_json::from_str::<LibraryMeta>(&meta_str) {
            meta.clips_count = clips.len();
            if let Ok(updated_meta) = serde_json::to_string_pretty(&meta) {
                let _ = std::fs::write(&meta_path, updated_meta);
            }
        }
    }

    let _guard = INDEX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = read_index(library_root);
    for entry in &mut entries {
        if entry.id == id {
            entry.clips_count = clips.len();
        }
    }
    write_index(library_root, &entries)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn update_session_reprocessed(
    library_root: &Path,
    id: &str,
    detected_language: Option<String>,
    selected_language: Option<String>,
    total_duration: f64,
    segments: &[Segment],
    peaks: &[AudioPeak],
    clips: &[ClipCandidate],
    timing: ProcessingTiming,
) -> Result<(), String> {
    let id = validate_session_id(id)?;
    let dir = library_root.join(id);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to access library session dir: {}", e))?;

    let transcript_data = LibraryTranscriptData {
        detected_language: detected_language.clone(),
        total_duration,
        segments: segments.to_vec(),
        peaks: peaks.to_vec(),
        clips: clips.to_vec(),
    };
    let transcript_json_path = dir.join("transcript.json");
    let json_bytes = serde_json::to_vec_pretty(&transcript_data)
        .map_err(|e| format!("Failed to serialize transcript.json: {}", e))?;
    std::fs::write(&transcript_json_path, &json_bytes)
        .map_err(|e| format!("Failed to write transcript.json: {}", e))?;

    let plain_txt = Exporter::transcript_to_txt(segments, peaks, true, true);
    let transcript_txt_path = dir.join("transcript.txt");
    std::fs::write(&transcript_txt_path, plain_txt.as_bytes())
        .map_err(|e| format!("Failed to write transcript.txt: {}", e))?;

    let txt_size_bytes = std::fs::metadata(&transcript_txt_path)
        .map(|m| m.len())
        .unwrap_or(0);
    let json_size_bytes = std::fs::metadata(&transcript_json_path)
        .map(|m| m.len())
        .unwrap_or(0);
    let transcript_size_bytes = txt_size_bytes + json_size_bytes;

    let meta_path = dir.join("meta.json");
    if let Ok(meta_str) = std::fs::read_to_string(&meta_path) {
        if let Ok(mut meta) = serde_json::from_str::<LibraryMeta>(&meta_str) {
            meta.detected_language = detected_language.clone();
            if selected_language.is_some() {
                meta.selected_language = selected_language.clone();
            }
            meta.total_duration = total_duration;
            meta.segments_count = segments.len();
            meta.peaks_count = peaks.len();
            meta.clips_count = clips.len();
            meta.has_transcript = true;
            meta.transcript_size_bytes = transcript_size_bytes;
            meta.timing = timing.clone();
            if let Ok(updated_meta) = serde_json::to_string_pretty(&meta) {
                let _ = std::fs::write(&meta_path, updated_meta);
            }
        }
    }

    {
        let _guard = INDEX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = read_index(library_root);
        for entry in &mut entries {
            if entry.id == id {
                entry.detected_language = detected_language.clone();
                if selected_language.is_some() {
                    entry.selected_language = selected_language.clone();
                }
                entry.total_duration = total_duration;
                entry.segments_count = segments.len();
                entry.peaks_count = peaks.len();
                entry.clips_count = clips.len();
                entry.has_transcript = true;
                entry.transcript_size_bytes = transcript_size_bytes;
                entry.timing = timing.clone();
            }
        }
        write_index(library_root, &entries)?;
    }

    AppLogger::info(format!(
        "Updated reprocessed transcript & {} clips for session {}.",
        clips.len(),
        id
    ));
    Ok(())
}

pub fn list_library(library_root: &Path) -> LibraryOverview {
    let _ = std::fs::create_dir_all(library_root);
    let mut entries = {
        let _guard = INDEX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        read_index(library_root)
    };

    // Refresh sizes/flags from disk so overview is always accurate
    entries.retain(|e| library_root.join(&e.id).join("meta.json").exists());
    for entry in &mut entries {
        let dir = library_root.join(&entry.id);
        let audio_opt = find_session_audio_file(&dir);
        let t_json = dir.join("transcript.json");
        let t_txt = dir.join("transcript.txt");
        let thumb_file = dir.join("thumbnail.jpg");

        entry.has_audio = audio_opt.is_some();
        entry.has_transcript = t_json.exists();
        entry.thumbnail_path = if thumb_file.exists() && thumb_file.is_file() {
            Some("thumbnail.jpg".to_string())
        } else {
            None
        };
        entry.audio_size_bytes = audio_opt
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);
        entry.transcript_size_bytes = std::fs::metadata(&t_json).map(|m| m.len()).unwrap_or(0)
            + std::fs::metadata(&t_txt).map(|m| m.len()).unwrap_or(0);
    }

    let total_audio_bytes = entries.iter().map(|e| e.audio_size_bytes).sum();
    let total_transcript_bytes = entries.iter().map(|e| e.transcript_size_bytes).sum();

    LibraryOverview {
        folder_path: library_root.to_string_lossy().to_string(),
        total_audio_bytes,
        total_transcript_bytes,
        entries,
    }
}

pub fn read_session_custom_clips(library_root: &Path, id: &str) -> Vec<SavedCustomClip> {
    let Ok(clean_id) = validate_session_id(id) else {
        return Vec::new();
    };
    let path = library_root.join(clean_id).join(CUSTOM_CLIPS_FILE);
    if !path.exists() {
        return Vec::new();
    }
    match std::fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str::<Vec<SavedCustomClip>>(&raw).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

pub fn write_session_custom_clips(
    library_root: &Path,
    id: &str,
    clips: &[SavedCustomClip],
) -> Result<(), String> {
    let clean_id = validate_session_id(id)?;
    let dir = library_root.join(clean_id);
    if !dir.exists() || !dir.join("meta.json").exists() {
        return Err(format!("Library session '{}' not found.", clean_id));
    }
    let path = dir.join(CUSTOM_CLIPS_FILE);
    let bytes = serde_json::to_vec_pretty(clips)
        .map_err(|e| format!("Failed to serialize custom_clips.json: {}", e))?;
    std::fs::write(&path, bytes)
        .map_err(|e| format!("Failed to write custom_clips.json: {}", e))?;
    Ok(())
}

pub fn load_session_by_id(
    library_root: &Path,
    id: &str,
) -> Result<(LibraryMeta, LibraryTranscriptData, Option<PathBuf>, Vec<SavedCustomClip>), String> {
    let id = validate_session_id(id)?;
    let dir = library_root.join(id);
    let meta_path = dir.join("meta.json");
    let transcript_path = dir.join("transcript.json");

    let meta_str = std::fs::read_to_string(&meta_path)
        .map_err(|e| format!("Failed to read library meta.json: {}", e))?;
    let mut meta: LibraryMeta = serde_json::from_str(&meta_str)
        .map_err(|e| format!("Failed to parse library meta.json: {}", e))?;

    let transcript_str = std::fs::read_to_string(&transcript_path)
        .map_err(|e| format!("Failed to read library transcript.json: {}", e))?;
    let transcript_data: LibraryTranscriptData = serde_json::from_str(&transcript_str)
        .map_err(|e| format!("Failed to parse library transcript.json: {}", e))?;

    let custom_clips = read_session_custom_clips(library_root, id);

    let audio_opt = if let Some(audio_p) = find_session_audio_file(&dir) {
        meta.has_audio = true;
        meta.audio_size_bytes = std::fs::metadata(&audio_p).map(|m| m.len()).unwrap_or(0);
        Some(audio_p)
    } else {
        meta.has_audio = false;
        meta.audio_size_bytes = 0;
        None
    };

    Ok((meta, transcript_data, audio_opt, custom_clips))
}

pub fn delete_session_audio(library_root: &Path, id: &str) -> Result<(), String> {
    let id = validate_session_id(id)?;
    let dir = library_root.join(id);
    for ext in SESSION_AUDIO_EXTS {
        let audio_p = dir.join(format!("audio.{}", ext));
        if audio_p.exists() {
            std::fs::remove_file(&audio_p)
                .map_err(|e| format!("Failed to delete {}: {}", audio_p.display(), e))?;
        }
    }

    let meta_path = dir.join("meta.json");
    if let Ok(meta_str) = std::fs::read_to_string(&meta_path) {
        if let Ok(mut meta) = serde_json::from_str::<LibraryMeta>(&meta_str) {
            meta.has_audio = false;
            meta.audio_size_bytes = 0;
            if let Ok(updated) = serde_json::to_string_pretty(&meta) {
                let _ = std::fs::write(&meta_path, updated);
            }
        }
    }

    {
        let _guard = INDEX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = read_index(library_root);
        for entry in &mut entries {
            if entry.id == id {
                entry.has_audio = false;
                entry.audio_size_bytes = 0;
            }
        }
        write_index(library_root, &entries)?;
    }
    AppLogger::info(format!("Deleted cached audio for library session {}.", id));
    Ok(())
}

pub fn delete_session(library_root: &Path, id: &str) -> Result<(), String> {
    let id = validate_session_id(id)?;
    let dir = library_root.join(id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)
            .map_err(|e| format!("Failed to delete library session folder: {}", e))?;
    }

    {
        let _guard = INDEX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = read_index(library_root);
        entries.retain(|e| e.id != id);
        write_index(library_root, &entries)?;
    }
    AppLogger::info(format!("Deleted library session {}.", id));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_youtube_id_canonicalization() {
        assert_eq!(
            extract_youtube_video_id("https://www.youtube.com/watch?v=tHVDFQKxskY&t=12s"),
            Some("tHVDFQKxskY".to_string())
        );
        assert_eq!(
            extract_youtube_video_id("https://youtu.be/tLirhotS6K8?si=abc"),
            Some("tLirhotS6K8".to_string())
        );
        assert_eq!(
            extract_youtube_video_id("https://www.youtube.com/live/dQw4w9WgXcQ?feature=share"),
            Some("dQw4w9WgXcQ".to_string())
        );
    }

    #[test]
    fn test_library_save_lookup_and_audio_delete() {
        let root = std::env::temp_dir().join(format!(
            "ytt_lib_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        let src_mp3 = root.join("src_tmp.mp3");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(&src_mp3, b"ID3fake_mp3_data").unwrap();

        let segs = vec![Segment {
            id: 1,
            start: 0.0,
            end: 5.0,
            start_formatted: "00:00:00".into(),
            end_formatted: "00:00:05".into(),
            text: "Test line".into(),
            words: Vec::new(),
            is_streamer: None,
            streamer_score: None,
        }];
        let timing = ProcessingTiming {
            download_secs: 1.2,
            peak_detection_secs: 0.8,
            transcription_secs: 3.4,
            total_secs: 5.4,
        };

        let (meta, _) = save_session(
            &root,
            "https://www.youtube.com/watch?v=tHVDFQKxskY",
            "Gta 6: Is Unreal?! / Part 3",
            &src_mp3,
            Some("UCtestchannel123".into()),
            Some("en".into()),
            Some("en".into()),
            60.0,
            &segs,
            &[],
            &[],
            timing.clone(),
        )
        .unwrap();

        assert_eq!(meta.id, "Gta 6 Is Unreal ! Part 3");
        assert_eq!(meta.source_key.as_deref(), Some("yt_tHVDFQKxskY"));
        assert!(root.join(&meta.id).join("audio.mp3").exists());
        assert!(root.join(&meta.id).join("transcript.txt").exists());
        assert!(root.join(&meta.id).join("transcript.json").exists());
        assert!(root.join(&meta.id).join("meta.json").exists());

        // Different YouTube ID with identical title gets " (2)" suffix
        let (meta2, _) = save_session(
            &root,
            "https://www.youtube.com/watch?v=tLirhotS6K8",
            "Gta 6: Is Unreal?! / Part 3",
            &src_mp3,
            None,
            Some("en".into()),
            Some("en".into()),
            60.0,
            &segs,
            &[],
            &[],
            timing,
        )
        .unwrap();
        assert_eq!(meta2.id, format!("{} (2)", meta.id));

        // Duplicate lookup via youtu.be shortlink should resolve to same session via source_key/video_id
        let found = find_existing_session(&root, "https://youtu.be/tHVDFQKxskY");
        assert!(found.is_some());
        let (loaded_meta, loaded_data, audio_opt, loaded_custom) = found.unwrap();
        assert_eq!(loaded_meta.id, meta.id);
        assert_eq!(loaded_data.segments.len(), 1);
        assert!(audio_opt.is_some());
        assert!(loaded_custom.is_empty());

        // Per-session custom clips persist inside custom_clips.json and delete cleanly with session
        let custom_sample = SavedCustomClip {
            candidate: ClipCandidate {
                id: "custom_1".into(),
                title: "Custom Highlight".into(),
                peak_energy: 0.5,
                words_per_sec: 2.0,
                start_sec: 0.0,
                end_sec: 15.0,
                duration_sec: 15.0,
                preview_text: "Hello streamer test".into(),
                hook_tags: vec![],
            },
            start_delta: Some(-2.0),
            end_delta: Some(5.0),
            aspect_ratio: None,
            webcam_position: None,
            webcam_crop: None,
            burn_captions: None,
        };
        write_session_custom_clips(&root, &meta.id, &[custom_sample]).unwrap();
        assert!(root.join(&meta.id).join("custom_clips.json").exists());
        let (_, _, _, loaded_custom_after) = load_session_by_id(&root, &meta.id).unwrap();
        assert_eq!(loaded_custom_after.len(), 1);
        assert_eq!(loaded_custom_after[0].end_delta, Some(5.0));

        // Validate title-based folder names & block path traversal
        assert!(validate_session_id("Gta 6 is Unreal Part 3").is_ok());
        assert!(validate_session_id("yt_tHVDFQKxskY").is_ok());
        assert!(validate_session_id("../secret").is_err());
        assert!(validate_session_id("a/b").is_err());
        assert!(validate_session_id("a\\b").is_err());

        // Delete audio only keeps transcript
        delete_session_audio(&root, &meta.id).unwrap();
        let (after_meta, _, after_audio, _) = load_session_by_id(&root, &meta.id).unwrap();
        assert!(!after_meta.has_audio);
        assert!(after_meta.has_transcript);
        assert!(after_audio.is_none());

        delete_session(&root, &meta.id).unwrap();
        assert!(!root.join(&meta.id).join("custom_clips.json").exists());
        delete_session(&root, &meta2.id).unwrap();
        assert!(list_library(&root).entries.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }
}
