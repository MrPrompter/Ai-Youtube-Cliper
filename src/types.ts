export type NavView = "input" | "transcript" | "clips" | "storage" | "custom" | "logs";

export type AppTheme = "vibe" | "dark";

export type NavLayout = "top" | "left";

export type WhisperModelId = "large-v3-turbo" | "large-v3" | "small";

export type LanguageMode = "en" | "hinglish" | "hi";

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
    id: "hinglish",
    label: "Hinglish",
    shortLabel: "Hinglish",
    hint: "Roman-script Hindi & English mix",
  },
  {
    id: "hi",
    label: "Hindi",
    shortLabel: "Hindi",
    hint: "Devanagari Hindi script",
  },
];

export function normalizeLanguageMode(raw?: string | null): LanguageMode | null {
  const clean = raw?.trim().toLowerCase();
  if (clean === "en" || clean === "hinglish" || clean === "hi") {
    return clean;
  }
  return null;
}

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

export interface CustomCaptionCue {
  id: string;
  start: number;
  end: number;
  text: string;
}

export interface CaptionStyleConfig {
  fontSize: number;
  bold: boolean;
  textColor: string;
  outlineColor: string;
  outlineWidth: number;
  shadow: number;
  backgroundBox: boolean;
  backgroundColor: string;
  backgroundOpacity: number;
  verticalPosition: number;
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
  burn_captions?: boolean | null;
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

const DEVANAGARI_TEST_RE = /[\u0900-\u097F।॥]/;
const DEVANAGARI_CHAR_RE = /[\u0900-\u097F]/;

const HINGLISH_WORD_DICT: Record<string, string> = {
  "मैं": "main", "में": "mein", "हूँ": "hoon", "हूं": "hoon", "है": "hai", "हैं": "hain",
  "हो": "ho", "था": "tha", "थी": "thi", "थे": "the", "थीं": "thin",
  "हाँ": "haan", "हां": "haan", "नहीं": "nahin", "नही": "nahi", "ना": "na", "मत": "mat",
  "क्या": "kya", "क्यों": "kyun", "क्योंकि": "kyunki", "कैसे": "kaise", "कहाँ": "kahan",
  "कहां": "kahan", "यहाँ": "yahan", "यहां": "yahan", "वहाँ": "wahan", "वहां": "wahan",
  "कौन": "kaun", "कब": "kab", "और": "aur", "भी": "bhi", "अभी": "abhi", "कभी": "kabhi",
  "ये": "ye", "यह": "yeh", "वो": "wo", "वह": "woh", "तो": "toh", "ही": "hi",
  "पर": "par", "पे": "pe", "से": "se", "ने": "ne", "को": "ko", "का": "ka",
  "के": "ke", "की": "ki", "कि": "ki", "हम": "hum", "तुम": "tum", "आप": "aap",
  "मेरा": "mera", "मेरी": "meri", "मेरे": "mere", "भाई": "bhai", "यार": "yaar",
  "अरे": "arre", "दोस्तों": "dosto", "दोस्त": "dost", "लोग": "log",
  "देखो": "dekho", "देख": "dekh", "सुनो": "suno", "रुको": "ruko", "चलो": "chalo",
  "बोलो": "bolo", "करो": "karo", "करना": "karna", "किया": "kiya", "दिया": "diya",
  "लिया": "liya", "गया": "gaya", "गई": "gayi", "गयी": "gayi", "रहा": "raha",
  "रही": "rahi", "रहे": "rahe", "होगा": "hoga", "हुआ": "hua", "अच्छा": "accha",
  "अच्छी": "acchi", "ठीक": "theek", "बहुत": "bahut", "ज्यादा": "zyada", "ज़्यादा": "zyada",
  "लेकिन": "lekin", "मगर": "magar", "अगर": "agar", "फिर": "phir", "अचानक": "achanak",
  "इसलिए": "isliye", "पहले": "pehle", "बाद": "baad", "सिर्फ": "sirf", "बस": "bas",
  "बिल्कुल": "bilkul", "एकदम": "ekdam", "मतलब": "matlab", "सच": "sach", "पता": "pata",
  "सही": "sahi", "गलत": "galat", "मजा": "maza", "मज़ा": "maza", "कमाल": "kamaal",
  "मस्त": "mast", "जबरदस्त": "zabardast", "ज़बरदस्त": "zabardast",
};

const HINGLISH_INDEP_VOWELS: Record<string, string> = {
  "अ": "a", "आ": "aa", "इ": "i", "ई": "ee", "उ": "u", "ऊ": "oo",
  "ऋ": "ri", "ए": "e", "ऐ": "ai", "ओ": "o", "औ": "au", "ऑ": "o", "ऍ": "e",
};

const HINGLISH_MATRAS: Record<string, string> = {
  "ा": "a", "ि": "i", "ी": "ee", "ु": "u", "ू": "oo",
  "ृ": "ri", "े": "e", "ै": "ai", "ो": "o", "ौ": "au", "ॉ": "o", "ॅ": "e",
};

const HINGLISH_CONSONANTS: Record<string, string> = {
  "क": "k", "ख": "kh", "ग": "g", "घ": "gh", "ङ": "ng",
  "च": "ch", "छ": "chh", "ज": "j", "झ": "jh", "ञ": "ny",
  "ट": "t", "ठ": "th", "ड": "d", "ढ": "dh", "ण": "n",
  "त": "t", "थ": "th", "द": "d", "ध": "dh", "न": "n",
  "प": "p", "फ": "ph", "ब": "b", "भ": "bh", "म": "m",
  "य": "y", "र": "r", "ल": "l", "व": "v",
  "श": "sh", "ष": "sh", "स": "s", "ह": "h", "ळ": "l",
};

function transliterateDevanagariWord(word: string): string {
  if (!word || !DEVANAGARI_CHAR_RE.test(word)) return word;
  const direct = HINGLISH_WORD_DICT[word];
  if (direct) return direct;

  type Unit =
    | { kind: "V" | "NASAL" | "OTHER" | "CHAL"; text: string }
    | { kind: "C"; base: string }
    | { kind: "CV"; base: string; vowel: string };

  const units: Unit[] = [];
  const chars = Array.from(word);
  let i = 0;
  while (i < chars.length) {
    const ch = chars[i];
    if (HINGLISH_INDEP_VOWELS[ch]) {
      units.push({ kind: "V", text: HINGLISH_INDEP_VOWELS[ch] });
      i++;
    } else if (HINGLISH_CONSONANTS[ch]) {
      let base = HINGLISH_CONSONANTS[ch];
      i++;
      if (i < chars.length && chars[i] === "़") {
        if (ch === "क") base = "q";
        else if (ch === "ज") base = "z";
        else if (ch === "फ") base = "f";
        i++;
      }
      if (i < chars.length && chars[i] === "्") {
        units.push({ kind: "CHAL", text: base });
        i++;
      } else if (i < chars.length && HINGLISH_MATRAS[chars[i]]) {
        units.push({ kind: "CV", base, vowel: HINGLISH_MATRAS[chars[i]] });
        i++;
      } else {
        units.push({ kind: "C", base });
      }
    } else if (ch === "ं" || ch === "ँ") {
      const next = chars[i + 1] ?? "";
      const nasal = ch === "ं" && ["प", "फ", "ब", "भ", "म"].includes(next) ? "m" : "n";
      units.push({ kind: "NASAL", text: nasal });
      i++;
    } else if (ch === "ः") {
      units.push({ kind: "NASAL", text: "h" });
      i++;
    } else if (ch === "।" || ch === "॥") {
      units.push({ kind: "OTHER", text: "." });
      i++;
    } else {
      const digitIdx = "०१२३४५६७८९".indexOf(ch);
      if (digitIdx >= 0) {
        units.push({ kind: "OTHER", text: String(digitIdx) });
      }
      i++;
    }
  }

  let out = "";
  for (let idx = 0; idx < units.length; idx++) {
    const u = units[idx];
    if (u.kind === "CV") {
      out += u.base + u.vowel;
    } else if (u.kind === "C") {
      const isLast =
        idx === units.length - 1 ||
        (idx === units.length - 2 &&
          (units[units.length - 1].kind === "NASAL" || units[units.length - 1].kind === "OTHER"));
      const prevHal = idx > 0 && units[idx - 1].kind === "CHAL";
      const prevVowel =
        idx > 0 && (units[idx - 1].kind === "V" || units[idx - 1].kind === "CV" || units[idx - 1].kind === "C");
      const nextCv = idx + 1 < units.length && units[idx + 1].kind === "CV";
      const dropSchwa =
        (isLast && units.length > 1 && !prevHal) || (idx > 0 && idx < units.length - 1 && prevVowel && !prevHal && nextCv);
      out += dropSchwa ? u.base : `${u.base}a`;
    } else {
      out += u.text;
    }
  }
  return out;
}

export function devanagariToRomanHinglish(text: string): string {
  if (!text || !DEVANAGARI_TEST_RE.test(text)) {
    return text;
  }
  let out = "";
  let span = "";
  let spanIsDev: boolean | null = null;
  for (const ch of text) {
    const isDev = DEVANAGARI_CHAR_RE.test(ch) && ch !== "।" && ch !== "॥";
    if (spanIsDev === null || isDev === spanIsDev) {
      span += ch;
      spanIsDev = isDev;
    } else {
      out += spanIsDev ? transliterateDevanagariWord(span) : span.replace(/[।॥]/g, ".");
      span = ch;
      spanIsDev = isDev;
    }
  }
  if (span) {
    out += spanIsDev ? transliterateDevanagariWord(span) : span.replace(/[।॥]/g, ".");
  }
  return out.replace(/[\u0900-\u097F]/g, "").replace(/  +/g, " ");
}

/**
 * Fallback helper so existing saved transcripts viewed/exported as Hinglish
 * can be Roman-converted without altering timestamps or audio_peaks.
 */
export function convertSegmentsToHinglish(segments: Segment[]): Segment[] {
  let changed = false;
  const next = segments.map((seg) => {
    const segHasDev = DEVANAGARI_TEST_RE.test(seg.text);
    const wordsHaveDev = seg.words.some((w) => DEVANAGARI_TEST_RE.test(w.word));
    if (!segHasDev && !wordsHaveDev) {
      return seg;
    }
    changed = true;
    return {
      ...seg,
      text: segHasDev ? devanagariToRomanHinglish(seg.text) : seg.text,
      words: wordsHaveDev
        ? seg.words.map((w) =>
            DEVANAGARI_TEST_RE.test(w.word)
              ? { ...w, word: devanagariToRomanHinglish(w.word) }
              : w
          )
        : seg.words,
    };
  });
  return changed ? next : segments;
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
