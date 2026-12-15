export type NavView = "input" | "transcript" | "clips" | "storage" | "custom" | "logs";

export type AppTheme = "vibe" | "dark";

export type NavLayout = "top" | "left";

export type WhisperModelId = "large-v3-turbo" | "large-v3" | "small";

export type LanguageMode = "hi" | "en";

export const LANGUAGE_MODES: {
  id: LanguageMode;
  label: string;
  shortLabel: string;
  hint: string;
  badge?: string;
}[] = [
  {
    id: "en",
    label: "English",
    shortLabel: "English",
    hint: "Standard English audio",
    badge: "Default",
  },
  {
    id: "hi",
    label: "Hindi / Hinglish",
    shortLabel: "Hindi / Hinglish",
    hint: "Bilingual Hindi & English audio",
  },
];

export interface WhisperModelOption {
  id: WhisperModelId;
  label: string;
  badge: string;
  vram: string;
  description: string;
}

export const WHISPER_MODELS: WhisperModelOption[] = [
  {
    id: "large-v3-turbo",
    label: "Whisper Large-v3-Turbo",
    badge: "DEFAULT",
    vram: "6 GB VRAM",
    description: "Best for clear audio and fast speed.",
  },
  {
    id: "large-v3",
    label: "Whisper Large-v3",
    badge: "MAX ACCURACY",
    vram: "7 GB VRAM",
    description: "Best for heavy accents or noisy audio.",
  },
  {
    id: "small",
    label: "Whisper Small",
    badge: "LIGHTWEIGHT",
    vram: "2 GB VRAM",
    description: "Best for short audio and quick drafts.",
  },
];

export interface Word {
  word: string;
  start: number;
  end: number;
  start_formatted?: string;
  end_formatted?: string;
  probability?: number;
}

export interface Segment {
  id: number;
  start: number;
  end: number;
  start_formatted: string;
  end_formatted: string;
  text: string;
  words: Word[];
  is_streamer?: boolean | null;
  streamer_score?: number | null;
}

export interface AudioPeak {
  timestamp_sec: number;
  timestamp_formatted: string;
  intensity: number;
  peak_type: string;
  streamer_confidence?: number | null;
}

export type ClipAspectRatio = "9:16" | "9:16+cam" | "1:1" | "16:9";

export type WebcamPosition = "top_left" | "mid_left" | "bottom_left";

export interface WebcamCropRect {
  x: number;
  y: number;
  w: number;
  h: number;
  cam_out_h?: number;
}

export interface ClipFramePreview {
  data_url: string;
  width: number;
  height: number;
}

export interface ClipCandidate {
  id: string;
  title: string;
  peak_energy: number;
  words_per_sec: number;
  start_sec: number;
  end_sec: number;
  duration_sec: number;
  preview_text: string;
  hook_tags: string[];
}

export interface SavedCustomClip extends ClipCandidate {
  start_delta?: number | null;
  end_delta?: number | null;
  aspect_ratio?: ClipAspectRatio | null;
  webcam_position?: WebcamPosition | null;
  webcam_crop?: WebcamCropRect | null;
}

export interface ProcessingTiming {
  download_secs: number;
  peak_detection_secs: number;
  transcription_secs: number;
  total_secs: number;
}

export interface LibraryMeta {
  id: string;
  title: string;
  source_kind: string;
  source_url: string | null;
  video_id: string | null;
  source_key?: string | null;
  channel_id?: string | null;
  local_file_path: string | null;
  created_at: string;
  total_duration: number;
  detected_language: string | null;
  selected_language?: string | null;
  segments_count: number;
  peaks_count: number;
  clips_count: number;
  has_audio: boolean;
  has_transcript: boolean;
  audio_size_bytes: number;
  transcript_size_bytes: number;
  thumbnail_path?: string | null;
  thumbnail_url?: string | null;
  timing: ProcessingTiming;
}

export interface LibraryOverview {
  folder_path: string;
  total_audio_bytes: number;
  total_transcript_bytes: number;
  entries: LibraryMeta[];
}

export interface LoadedSessionPayload {
  meta: LibraryMeta;
  stream_url: string | null;
  thumbnail_url?: string | null;
  detected_language: string | null;
  segments: Segment[];
  peaks: AudioPeak[];
  clips: ClipCandidate[];
  custom_clips?: SavedCustomClip[];
}

export interface StartTranscriptionResult {
  run_id: number;
  cached_session: LoadedSessionPayload | null;
}

export interface AppSettings {
  theme: AppTheme;
  nav_layout: NavLayout;
  load_thumbnails: boolean;
}

export interface ThumbnailReadyPayload {
  session_id: string;
  thumbnail_url: string | null;
}

export interface FindMoreClipsResponse {
  added_clips: ClipCandidate[];
  all_clips: ClipCandidate[];
  exhausted: boolean;
}

export interface AppUpdateReport {
  ytdlp_status: string;
  app_current_version: string;
  app_latest_version: string | null;
  app_update_available: boolean;
  release_url: string | null;
  repo_configured: boolean;
  summary: string;
}

export interface AttachCustomMediaResponse {
  title: string;
  duration: number;
  stream_url: string | null;
  source_url: string | null;
  cached_session: LoadedSessionPayload | null;
}

export interface LocalMediaMeta {
  path: string;
  file_name: string;
  size_bytes: number;
  size_formatted: string;
  duration: number;
  is_video: boolean;
}

export interface EnvironmentProbe {
  gpu: {
    available: boolean;
    vendor: "nvidia" | "amd" | "cpu";
    display_label: string;
  };
  whisper: {
    worker_present: boolean;
    python_ready: boolean;
    cuda_available: boolean;
    amd_accel_available: boolean;
    ffmpeg_available: boolean;
    summary: string;
  };
  ready: boolean;
}

export type LogLevel = "INFO" | "WARN" | "ERROR" | "CRASH" | "DEBUG";

export interface LogEntry {
  timestamp: string;
  level: LogLevel;
  message: string;
  details: string | null;
  event_key?: string | null;
}

export interface LogsResponse {
  entries: LogEntry[];
  error_count: number;
}

export interface CmdLogLine {
  timestamp: string;
  source: "CMD" | "YT-DLP" | "WHISPER" | "FFMPEG" | "APP" | string;
  stream: "stdout" | "stderr" | "info" | "warn" | "error" | string;
  line: string;
}

export type PipelineEventPayload =
  | { kind: "stage_update"; run_id: number; stage: string; progress: number; message: string }
  | {
      kind: "media_info";
      run_id: number;
      title: string;
      duration: number;
      audio_path: string;
      stream_url: string | null;
      thumbnail_url?: string | null;
    }
  | { kind: "acoustic_peaks"; run_id: number; peaks: AudioPeak[] }
  | { kind: "whisper_status"; run_id: number; progress: number; message: string }
  | { kind: "whisper_info"; run_id: number; detected_language: string | null; total_duration: number }
  | {
      kind: "whisper_segment";
      run_id: number;
      progress: number;
      segment: Segment;
      count: number;
      current_sec: number;
      total_dur: number;
      speed: number;
    }
  | { kind: "transcription_done"; run_id: number; detected_language: string | null; segments: Segment[] }
  | { kind: "clips_ready"; run_id: number; clips: ClipCandidate[] }
  | {
      kind: "success";
      run_id: number;
      message: string;
      elapsed_secs: number;
      from_library: boolean;
      session_id?: string | null;
      timing: ProcessingTiming;
    }
  | { kind: "cancelled"; run_id: number }
  | { kind: "error"; run_id: number; error: string };

export interface ActionResponse {
  ok: boolean;
  action: string;
  message: string;
  data: Record<string, unknown>;
}

export interface ToastItem {
  id: string;
  title: string;
  description?: string;
  variant: "info" | "success" | "warning" | "error";
  durationMs: number;
}

export type DownloadStatus =
  | "starting"
  | "downloading"
  | "processing"
  | "completed"
  | "cancelled"
  | "error";

export interface DownloadProgressPayload {
  id: string;
  kind: string;
  title: string;
  status: DownloadStatus;
  progress: number;
  downloaded_bytes: number | null;
  total_bytes: number | null;
  speed: string | null;
  eta: string | null;
  message: string;
}

export interface ToolsSetupProgressPayload {
  active: boolean;
  current_tool: string;
  percent: number;
  status: string;
}

export function extractYouTubeVideoId(rawUrl: string): string | null {
  const trimmed = rawUrl.trim();
  if (!trimmed) return null;
  try {
    const parsed = new URL(trimmed);
    const host = parsed.hostname.toLowerCase();
    if (host.includes("youtu.be")) {
      const seg = parsed.pathname.split("/").filter(Boolean)[0];
      return seg || null;
    }
    if (host.includes("youtube.com")) {
      const vParam = parsed.searchParams.get("v");
      if (vParam) return vParam;
      const parts = parsed.pathname.split("/").filter(Boolean);
      if (parts.length >= 2 && ["live", "shorts", "embed", "v"].includes(parts[0])) {
        return parts[1];
      }
    }
  } catch {
    return null;
  }
  return null;
}

export function isYouTubeUrl(rawUrl: string | null | undefined): boolean {
  if (!rawUrl) return false;
  return extractYouTubeVideoId(rawUrl) !== null;
}

export function buildYouTubeTimestampUrl(rawUrl: string, startSec: number): string | null {
  const videoId = extractYouTubeVideoId(rawUrl);
  if (!videoId) return null;
  const t = Math.max(0, Math.floor(startSec));
  return `https://www.youtube.com/watch?v=${encodeURIComponent(videoId)}&t=${t}s`;
}

export function formatSeconds(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const hrs = Math.floor(total / 3600);
  const mins = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  const pad = (n: number) => n.toString().padStart(2, "0");
  if (hrs > 0) {
    return `${pad(hrs)}:${pad(mins)}:${pad(secs)}`;
  }
  return `${pad(mins)}:${pad(secs)}`;
}

export function formatDurationDetailed(seconds: number): string {
  const clamped = Math.max(0, seconds);
  const mins = Math.floor(clamped / 60);
  const rem = clamped - mins * 60;
  const minsStr = mins.toString().padStart(2, "0");
  const secStr = rem.toFixed(1).padStart(4, "0");
  return `${minsStr}:${secStr}`;
}

export function formatHumanDuration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return "0s";
  const rounded = Math.round(seconds);
  if (rounded < 60) {
    if (seconds > 0 && seconds < 1) {
      return `${seconds.toFixed(1)}s`;
    }
    return `${rounded}s`;
  }
  const hrs = Math.floor(rounded / 3600);
  const mins = Math.floor((rounded % 3600) / 60);
  const secs = rounded % 60;
  if (hrs > 0) {
    return secs > 0 ? `${hrs}h ${mins}m ${secs}s` : `${hrs}h ${mins}m`;
  }
  return secs > 0 ? `${mins}m ${secs}s` : `${mins}m`;
}

export function formatReadableLogTime(raw: string): string {
  const trimmed = raw.trim();
  if (/^\d{1,2}:\d{2}\s*(AM|PM)$/i.test(trimmed)) {
    return trimmed;
  }
  const match = /^(\d{2}):(\d{2}):\d{2}/.exec(trimmed);
  if (match) {
    const h24 = parseInt(match[1], 10);
    const mins = match[2];
    const period = h24 >= 12 ? "PM" : "AM";
    const h12 = h24 % 12 === 0 ? 12 : h24 % 12;
    return `${h12}:${mins} ${period}`;
  }
  return trimmed;
}

export function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) {
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }
  if (bytes >= 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }
  if (bytes >= 1024) {
    return `${Math.round(bytes / 1024)} KB`;
  }
  return `${bytes} B`;
}

export function formatPeakBracket(peak: AudioPeak): string {
  return `[Audio Peak @ ${peak.timestamp_formatted} - ${peak.peak_type} (${Math.round(peak.intensity * 100)}%)]`;
}

export type MergedTranscriptLine =
  | {
      kind: "segment";
      key: string;
      startSec: number;
      startFormatted: string;
      text: string;
      inlinePeaks: AudioPeak[];
    }
  | {
      kind: "peak";
      key: string;
      peak: AudioPeak;
    };

export function buildMergedTranscript(segments: Segment[], peaks: AudioPeak[]): MergedTranscriptLine[] {
  const sortedPeaks = [...peaks].sort((a, b) => a.timestamp_sec - b.timestamp_sec);
  const lines: MergedTranscriptLine[] = [];
  let peakIdx = 0;

  for (const seg of segments) {
    while (peakIdx < sortedPeaks.length && sortedPeaks[peakIdx].timestamp_sec < seg.start) {
      const p = sortedPeaks[peakIdx];
      lines.push({ kind: "peak", key: `peak-${peakIdx}-${p.timestamp_sec}`, peak: p });
      peakIdx++;
    }

    const inlinePeaks: AudioPeak[] = [];
    while (peakIdx < sortedPeaks.length && sortedPeaks[peakIdx].timestamp_sec <= seg.end) {
      inlinePeaks.push(sortedPeaks[peakIdx]);
      peakIdx++;
    }

    lines.push({
      kind: "segment",
      key: `seg-${seg.id}-${seg.start}`,
      startSec: seg.start,
      startFormatted: seg.start_formatted,
      text: seg.text,
      inlinePeaks,
    });
  }

  while (peakIdx < sortedPeaks.length) {
    const p = sortedPeaks[peakIdx];
    lines.push({ kind: "peak", key: `peak-tail-${peakIdx}-${p.timestamp_sec}`, peak: p });
    peakIdx++;
  }

  return lines;
}

export function formatTranscriptLineText(
  line: MergedTranscriptLine,
  includeTimestamps: boolean,
  includePeaks: boolean
): string | null {
  if (line.kind === "segment") {
    let out = "";
    if (includeTimestamps) {
      out += `[${line.startFormatted}] `;
    }
    out += line.text.trim();
    if (includePeaks && line.inlinePeaks.length > 0) {
      for (const p of line.inlinePeaks) {
        out += ` ${formatPeakBracket(p)}`;
      }
    }
    return out;
  }

  if (includePeaks) {
    return formatPeakBracket(line.peak);
  }
  return null;
}

export function buildFullTranscriptText(
  segments: Segment[],
  peaks: AudioPeak[],
  includeTimestamps: boolean,
  includePeaks: boolean
): string {
  const merged = buildMergedTranscript(segments, peaks);
  const out: string[] = [];
  for (const line of merged) {
    const formatted = formatTranscriptLineText(line, includeTimestamps, includePeaks);
    if (formatted && formatted.trim().length > 0) {
      out.push(formatted);
    }
  }
  return out.join("\n");
}
