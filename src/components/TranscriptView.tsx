import { useMemo, useState } from "react";
import { motion } from "framer-motion";
import {
  ArrowLeft,
  Copy,
  Flame,
  Loader2,
  Play,
  Save,
  Search,
  Subtitles,
  X,
} from "lucide-react";
import {
  buildFullTranscriptText,
  buildMergedTranscript,
  formatPeakBracket,
  formatTranscriptLineText,
  type AudioPeak,
  type NavLayout,
  type Segment,
} from "../types";

interface TranscriptViewProps {
  segments: Segment[];
  visiblePeaks: AudioPeak[];
  detectedLanguage: string | null;
  navLayout?: NavLayout;
  isProcessing: boolean;
  hasAudioLoaded: boolean;
  includeTimestamps: boolean;
  onToggleTimestamps: (val: boolean) => void;
  includePeaks: boolean;
  onTogglePeaks: (val: boolean) => void;
  onCopyFull: () => void;
  onCopyLine: (text: string) => void;
  onSaveTxt: () => void;
  onSaveSrt: () => void;
  onSeekAudio: (seconds: number) => void;
  onGoToStudio: () => void;
}

export function TranscriptView({
  segments,
  visiblePeaks,
  detectedLanguage,
  navLayout = "top",
  isProcessing,
  hasAudioLoaded,
  includeTimestamps,
  onToggleTimestamps,
  includePeaks,
  onTogglePeaks,
  onCopyFull,
  onCopyLine,
  onSaveTxt,
  onSaveSrt,
  onSeekAudio,
  onGoToStudio,
}: TranscriptViewProps) {
  const [search, setSearch] = useState("");
  const [mode, setMode] = useState<"interactive" | "plain">("interactive");

  const mergedLines = useMemo(
    () => buildMergedTranscript(segments, visiblePeaks),
    [segments, visiblePeaks]
  );

  const query = search.trim().toLowerCase();

  const plainText = useMemo(() => {
    const raw = buildFullTranscriptText(segments, visiblePeaks, includeTimestamps, includePeaks);
    if (!query) return raw;
    return raw
      .split("\n")
      .filter((line) => line.toLowerCase().includes(query))
      .join("\n");
  }, [segments, visiblePeaks, includeTimestamps, includePeaks, query]);

  if (segments.length === 0 && visiblePeaks.length === 0) {
    return (
      <div
        className={`flex flex-1 min-h-[calc(100vh-6rem)] w-full items-center justify-center ${
          navLayout === "left" ? "pl-[256px] pr-8 min-[1280px]:px-6" : "px-6"
        }`}
      >
        <motion.div
          initial={{ opacity: 0, y: 12 }}
          animate={{ opacity: 1, y: 0 }}
          className="mx-auto flex w-full max-w-xl flex-col items-center rounded-3xl glass-panel px-8 py-14 text-center shadow-glass"
        >
          {isProcessing ? (
            <>
              <Loader2 className="h-8 w-8 animate-spin text-cyan-300" />
              <h3 className="mt-4 text-lg font-semibold text-[#F5F5FA]">
                Streaming Live Transcript...
              </h3>
              <p className="mt-1.5 text-xs text-zinc-300">
                Segments appear here in real time as Whisper decodes your audio.
              </p>
            </>
          ) : (
            <>
              <h3 className="text-lg font-semibold text-[#F5F5FA]">No Transcript Yet</h3>
              <p className="mt-1.5 text-xs text-zinc-300">
                Paste a link or attach an audio/video file in Start to start transcribing.
              </p>
              <button
                type="button"
                onClick={onGoToStudio}
                className="mt-6 inline-flex items-center gap-2 rounded-full studio-accent-pill px-5 py-2 text-xs font-semibold text-white shadow-[0_0_24px_-4px_rgba(236,72,153,0.6)] transition-transform hover:scale-[1.02]"
              >
                <ArrowLeft className="h-3.5 w-3.5" />
                <span>Back to Start</span>
              </button>
            </>
          )}
        </motion.div>
      </div>
    );
  }

  return (
    <motion.div
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      className={`mx-auto w-full max-w-[1720px] space-y-4 pb-8 ${
        navLayout === "left" ? "pl-[256px] pr-8" : "px-6"
      }`}
    >
      {/* Floating Glass Toolbar */}
      <div className="rounded-3xl glass-panel p-4 shadow-glass">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={onCopyFull}
              className="inline-flex items-center gap-1.5 rounded-full studio-accent-pill px-4 py-1.5 text-xs font-semibold text-white shadow-[0_0_20px_-6px_rgba(236,72,153,0.7)] transition-transform hover:scale-[1.02]"
            >
              <Copy className="h-3.5 w-3.5" />
              <span>Copy Transcript</span>
            </button>

            <button
              type="button"
              onClick={onSaveTxt}
              className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.1] bg-white/[0.05] px-3.5 py-1.5 text-xs font-medium text-[#F5F5FA] transition-colors hover:border-white/25 hover:bg-white/[0.1]"
            >
              <Save className="h-3.5 w-3.5 text-pink-300" />
              <span>Export .txt</span>
            </button>

            {segments.length > 0 && (
              <button
                type="button"
                onClick={onSaveSrt}
                className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.1] bg-white/[0.05] px-3.5 py-1.5 text-xs font-medium text-[#F5F5FA] transition-colors hover:border-white/25 hover:bg-white/[0.1]"
              >
                <Subtitles className="h-3.5 w-3.5 text-cyan-300" />
                <span>Save .SRT</span>
              </button>
            )}

            <label className="ml-1 flex cursor-pointer items-center gap-1.5 rounded-full border border-white/[0.08] bg-white/[0.04] px-3 py-1.5 text-xs text-zinc-300 hover:text-[#F5F5FA]">
              <input
                type="checkbox"
                checked={includeTimestamps}
                onChange={(e) => onToggleTimestamps(e.target.checked)}
                className="accent-indigo-400"
              />
              <span>Timestamps</span>
            </label>

            <label className="flex cursor-pointer items-center gap-1.5 rounded-full border border-white/[0.08] bg-white/[0.04] px-3 py-1.5 text-xs text-zinc-300 hover:text-[#F5F5FA]">
              <input
                type="checkbox"
                checked={includePeaks}
                onChange={(e) => onTogglePeaks(e.target.checked)}
                className="accent-cyan-400"
              />
              <span>Audio Peaks</span>
            </label>
          </div>

          {/* Mode Pill Switcher */}
          <div className="flex items-center rounded-full border border-white/[0.09] bg-black/30 p-0.5">
            <button
              type="button"
              onClick={() => setMode("interactive")}
              className={`rounded-full px-3.5 py-1 text-xs font-medium transition-colors ${
                mode === "interactive"
                  ? "bg-white/[0.14] text-[#F5F5FA]"
                  : "text-zinc-300 hover:text-[#F5F5FA]"
              }`}
            >
              Interactive
            </button>
            <button
              type="button"
              onClick={() => setMode("plain")}
              className={`rounded-full px-3.5 py-1 text-xs font-medium transition-colors ${
                mode === "plain"
                  ? "bg-white/[0.14] text-[#F5F5FA]"
                  : "text-zinc-300 hover:text-[#F5F5FA]"
              }`}
            >
              Plain Text
            </button>
          </div>
        </div>

        {/* Search & Stats Row */}
        <div className="mt-3 flex flex-wrap items-center justify-between gap-3 border-t border-white/[0.07] pt-3">
          <div className="relative flex min-w-[240px] flex-1 items-center">
            <Search className="pointer-events-none absolute left-3.5 h-3.5 w-3.5 text-zinc-400" />
            <input
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Filter Hindi, English, Hinglish, or Audio Peak..."
              className="h-9 w-full rounded-full border border-white/[0.09] bg-black/35 pl-9 pr-9 text-xs text-[#F5F5FA] placeholder:text-zinc-400 focus:border-white/25 focus:outline-none"
            />
            {search && (
              <button
                type="button"
                onClick={() => setSearch("")}
                className="absolute right-3 rounded-full p-0.5 text-zinc-400 hover:text-[#F5F5FA]"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>

          <div className="flex items-center gap-2">
            {detectedLanguage && (
              <span className="rounded-full border border-cyan-400/30 bg-cyan-400/10 px-2.5 py-0.5 font-mono text-[10px] font-semibold uppercase text-cyan-300">
                LANG {detectedLanguage}
              </span>
            )}
            <span className="rounded-full bg-white/[0.05] px-3 py-0.5 font-mono text-[11px] text-zinc-300">
              {segments.length} segments • {visiblePeaks.length} peaks
            </span>
          </div>
        </div>
      </div>

      {/* Transcript Body */}
      {mode === "plain" ? (
        <div className="rounded-3xl glass-panel p-5 shadow-glass">
          <textarea
            readOnly
            value={plainText}
            rows={20}
            className="w-full resize-y rounded-2xl border border-white/[0.07] bg-black/35 p-4 text-[13.5px] leading-relaxed text-[#F5F5FA] focus:border-white/20 focus:outline-none"
          />
        </div>
      ) : (
        <div className="space-y-2.5">
          {mergedLines.map((line) => {
            const plain = formatTranscriptLineText(line, includeTimestamps, includePeaks);
            if (!plain) return null;
            if (query && !plain.toLowerCase().includes(query)) return null;

            if (line.kind === "peak") {
              const peak = line.peak;
              return (
                <div
                  key={line.key}
                  className="flex items-center justify-between gap-3 rounded-full glass-panel px-4 py-2 transition-colors hover:border-pink-400/35"
                >
                  <button
                    type="button"
                    onClick={() => hasAudioLoaded && onSeekAudio(peak.timestamp_sec)}
                    disabled={!hasAudioLoaded}
                    className="inline-flex items-center gap-2 rounded-full bg-pink-500/10 border border-pink-400/30 px-3 py-1 font-mono text-xs font-medium text-pink-200 transition-colors hover:bg-pink-500/20 disabled:opacity-60"
                  >
                    <Flame className="h-3.5 w-3.5 text-pink-400" />
                    <span>{formatPeakBracket(peak)}</span>
                  </button>

                  <button
                    type="button"
                    onClick={() => onCopyLine(plain)}
                    className="flex h-7 w-7 items-center justify-center rounded-full border border-white/[0.08] bg-white/[0.04] text-zinc-300 transition-colors hover:bg-white/[0.1] hover:text-white"
                    title="Copy peak marker"
                  >
                    <Copy className="h-3.5 w-3.5" />
                  </button>
                </div>
              );
            }

            return (
              <div
                key={line.key}
                className="group rounded-3xl glass-panel px-5 py-3.5 transition-colors hover:border-white/20 hover:bg-white/[0.04]"
              >
                <div className="flex items-start justify-between gap-3">
                  <div className="flex min-w-0 flex-1 items-start gap-3">
                    {includeTimestamps && (
                      <button
                        type="button"
                        onClick={() => hasAudioLoaded && onSeekAudio(line.startSec)}
                        disabled={!hasAudioLoaded}
                        title={
                          hasAudioLoaded
                            ? `Play audio from ${line.startFormatted}`
                            : "Audio playback ready once media is loaded"
                        }
                        className="mt-0.5 inline-flex shrink-0 items-center gap-1.5 rounded-full border border-indigo-400/30 bg-indigo-500/10 px-2.5 py-0.5 font-mono text-[11px] font-medium text-indigo-200 transition-colors hover:border-indigo-300/60 hover:bg-indigo-500/20 disabled:opacity-60"
                      >
                        <Play className="h-2.5 w-2.5 fill-current" />
                        <span>{line.startFormatted}</span>
                      </button>
                    )}

                    <div className="min-w-0 flex-1">
                      <p className="text-[13.5px] leading-relaxed text-[#F5F5FA]">
                        {line.text.trim()}
                      </p>

                      {includePeaks && line.inlinePeaks.length > 0 && (
                        <div className="mt-2 flex flex-wrap gap-1.5">
                          {line.inlinePeaks.map((peak, idx) => (
                            <button
                              key={`${line.key}-p-${idx}`}
                              type="button"
                              onClick={() => hasAudioLoaded && onSeekAudio(peak.timestamp_sec)}
                              disabled={!hasAudioLoaded}
                              className="inline-flex items-center gap-1.5 rounded-full border border-cyan-400/30 bg-cyan-400/10 px-2.5 py-0.5 font-mono text-[11px] font-medium text-cyan-200 transition-colors hover:bg-cyan-400/20 disabled:opacity-60"
                            >
                              <Flame className="h-3 w-3 text-pink-400" />
                              <span>{formatPeakBracket(peak)}</span>
                            </button>
                          ))}
                        </div>
                      )}
                    </div>
                  </div>

                  <button
                    type="button"
                    onClick={() => onCopyLine(plain)}
                    className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full border border-white/[0.08] bg-white/[0.04] text-zinc-300 opacity-75 transition-all hover:bg-white/[0.12] hover:text-white group-hover:opacity-100"
                    title="Copy line"
                  >
                    <Copy className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </motion.div>
  );
}
