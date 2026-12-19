import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AnimatePresence, motion } from "framer-motion";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Clock,
  FileAudio,
  FileText,
  FolderOpen,
  HardDrive,
  Home,
  Link2,
  Loader2,
  Plus,
  Scissors,
  Sparkles,
  Trash2,
} from "lucide-react";
import {
  formatSeconds,
  isYouTubeUrl,
  type ClipAspectRatio,
  type ClipCandidate,
  type NavLayout,
  type Segment,
  type WebcamCropRect,
  type WebcamPosition,
} from "../types";
import { parseCustomTimestamps } from "../utils/timestampParser";
import {
  ClipCard,
  type ClipTrimEdit,
} from "./ClipCard";

interface CustomClipsViewProps {
  activeSessionId: string | null;
  navLayout?: NavLayout;
  customClips: ClipCandidate[];
  segments: Segment[];
  totalDuration: number;
  mediaTitle: string;
  isProcessing: boolean;
  hasAudioLoaded: boolean;
  hasExportSource: boolean;
  sourceUrl: string | null;
  thumbnailUrl?: string | null;
  thumbnailLoading?: boolean;
  showThumbnail?: boolean;
  activePlayingClipId: string | null;
  audioPlaying: boolean;
  audioPositionSecs: number;
  exportingClipIds: Set<string>;
  reviewedClipIds: Set<string>;
  customEdits: Record<string, ClipTrimEdit>;
  onAddCustomClips: (newClips: ClipCandidate[]) => void;
  onRemoveCustomClip: (clipId: string) => void;
  onClearCustomClips: () => void;
  onToggleReviewedClip: (clipId: string) => void;
  onUpdateCustomEdit: (clipId: string, patch: Partial<ClipTrimEdit>) => void;
  onAttachSource: (urlOrPath: string) => Promise<void>;
  onBrowseLocalSource: () => Promise<void>;
  onGoToStorage: () => void;
  onGoToStart: () => void;
  onPlayClip: (clipId: string, startSec: number, endSec: number) => void;
  onPauseAudio: () => void;
  onScrubAudio: (clipId: string, targetSec: number) => void;
  onStepAudio: (clipId: string, deltaSec: number, fallbackAnchorSec: number) => void;
  onOpenYouTube: (startSec: number) => void;
  onExportClip: (
    clip: ClipCandidate,
    startSec: number,
    endSec: number,
    aspectRatio: ClipAspectRatio,
    webcamPosition: WebcamPosition,
    webcamCrop: WebcamCropRect | undefined,
    burnCaptions: boolean
  ) => void;
  onToast: (
    title: string,
    variant?: "info" | "success" | "warning" | "error",
    description?: string
  ) => void;
}

export function CustomClipsView({
  activeSessionId,
  navLayout = "top",
  customClips,
  segments,
  totalDuration,
  mediaTitle,
  isProcessing,
  hasAudioLoaded,
  hasExportSource,
  sourceUrl,
  thumbnailUrl = null,
  thumbnailLoading = false,
  showThumbnail = false,
  activePlayingClipId,
  audioPlaying,
  audioPositionSecs,
  exportingClipIds,
  reviewedClipIds,
  customEdits,
  onAddCustomClips,
  onRemoveCustomClip,
  onClearCustomClips,
  onToggleReviewedClip,
  onUpdateCustomEdit,
  onAttachSource,
  onBrowseLocalSource,
  onGoToStorage,
  onGoToStart,
  onPlayClip,
  onPauseAudio,
  onScrubAudio,
  onStepAudio,
  onOpenYouTube,
  onExportClip,
  onToast,
}: CustomClipsViewProps) {
  const [timestampInput, setTimestampInput] = useState("");
  const [sourceInput, setSourceInput] = useState("");
  const [attachingSource, setAttachingSource] = useState(false);
  const [importingTxt, setImportingTxt] = useState(false);
  const [activeIndex, setActiveIndex] = useState(0);
  const [slideDirection, setSlideDirection] = useState<1 | -1>(1);

  const showYouTubeButton = isYouTubeUrl(sourceUrl);
  const safeIndex = customClips.length > 0 ? Math.min(activeIndex, customClips.length - 1) : 0;

  useEffect(() => {
    if (customClips.length === 0 && activeIndex !== 0) {
      setActiveIndex(0);
    } else if (customClips.length > 0 && activeIndex >= customClips.length) {
      setActiveIndex(customClips.length - 1);
    }
  }, [customClips.length, activeIndex]);

  const goToIndex = useCallback(
    (nextIdx: number, dir: 1 | -1) => {
      if (customClips.length <= 1) return;
      const clamped = (nextIdx + customClips.length) % customClips.length;
      if (clamped === safeIndex) return;
      onPauseAudio();
      setSlideDirection(dir);
      setActiveIndex(clamped);
    },
    [customClips.length, safeIndex, onPauseAudio]
  );

  useEffect(() => {
    if (customClips.length <= 1) return;
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const isTyping =
        target?.tagName === "INPUT" ||
        target?.tagName === "TEXTAREA" ||
        target?.tagName === "SELECT" ||
        target?.isContentEditable;
      if (isTyping || document.querySelector('[data-caption-modal="true"]')) return;

      if (e.key === "ArrowLeft") {
        e.preventDefault();
        goToIndex(safeIndex - 1, -1);
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        goToIndex(safeIndex + 1, 1);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [customClips.length, safeIndex, goToIndex]);

  const handleImportTxt = async () => {
    if (importingTxt) return;
    setImportingTxt(true);
    try {
      const content = await invoke<string | null>("pick_and_read_txt_file");
      if (content === null) return;
      const { clips } = parseCustomTimestamps(content, segments, totalDuration);
      if (clips.length === 0) {
        onToast(
          "No Valid Timestamps Found",
          "warning",
          "The selected .txt file did not contain recognizable timestamps."
        );
        return;
      }
      onAddCustomClips(clips);
      onToast(
        `Imported ${clips.length} Custom Clip${clips.length === 1 ? "" : "s"}`,
        "success",
        "Added timestamps from .txt file into Custom Clips."
      );
    } catch (err) {
      onToast("Import .txt Failed", "error", String(err));
    } finally {
      setImportingTxt(false);
    }
  };

  const getEdit = (clip: ClipCandidate): ClipTrimEdit =>
    customEdits[clip.id] ?? { startDelta: 0, endDelta: 0, aspectRatio: "9:16" };

  const handleParseAndAdd = () => {
    if (!timestampInput.trim()) {
      onToast("No Timestamps Entered", "warning", "Paste one or more timestamps first.");
      return;
    }

    const { clips, skippedLines } = parseCustomTimestamps(
      timestampInput,
      segments,
      totalDuration
    );

    if (clips.length === 0) {
      onToast(
        "Could Not Parse Timestamps",
        "warning",
        "Use formats like 01:23 - 02:10, 01:23-02:10 Title, or 04:15."
      );
      return;
    }

    onAddCustomClips(clips);
    setTimestampInput("");

    if (skippedLines.length > 0) {
      onToast(
        `Added ${clips.length} Custom Clip${clips.length === 1 ? "" : "s"}`,
        "info",
        `${skippedLines.length} line(s) didn't contain a valid timestamp and were skipped.`
      );
    } else {
      onToast(
        `Added ${clips.length} Custom Clip${clips.length === 1 ? "" : "s"}`,
        "success",
        hasAudioLoaded
          ? "Ready to preview audio, trim, and export."
          : "Attach or load media to hear audio and export."
      );
    }
  };

  const handleAttachUrl = async () => {
    const trimmed = sourceInput.trim();
    if (!trimmed) return;
    setAttachingSource(true);
    try {
      await onAttachSource(trimmed);
      setSourceInput("");
    } finally {
      setAttachingSource(false);
    }
  };

  const mediaCeiling =
    totalDuration > 0
      ? totalDuration
      : customClips.reduce((m, c) => Math.max(m, c.end_sec), 0) + 60;

  if (!activeSessionId) {
    return (
      <motion.div
        initial={{ opacity: 0, y: 10 }}
        animate={{ opacity: 1, y: 0 }}
        className={`flex flex-1 min-h-[calc(100vh-6rem)] w-full items-center justify-center ${
          navLayout === "left" ? "pl-[256px] pr-8 min-[1280px]:px-6" : "px-6"
        }`}
      >
        <div className="mx-auto flex w-full max-w-xl flex-col items-center rounded-3xl glass-panel px-8 py-14 text-center shadow-glass">
          <div className="flex h-12 w-12 items-center justify-center rounded-2xl border border-cyan-400/25 bg-cyan-400/10">
            <Scissors className="h-6 w-6 text-cyan-300" />
          </div>
          <h3 className="mt-4 text-xl font-semibold text-[#F5F5FA]">
            No Session Loaded
          </h3>
          <p className="mt-2 max-w-md text-sm leading-relaxed text-zinc-300">
            Custom clips are saved per session. Load a saved session from Storage or process a video in Start first.
          </p>
          <div className="mt-6 flex flex-wrap items-center justify-center gap-3">
            <button
              type="button"
              onClick={onGoToStorage}
              className="inline-flex h-11 items-center gap-2 rounded-full studio-accent-pill px-5 text-sm font-semibold text-white shadow-[0_0_24px_-6px_rgba(236,72,153,0.65)] transition-transform hover:scale-[1.02]"
            >
              <HardDrive className="h-4 w-4" />
              <span>Go to Storage</span>
            </button>
            <button
              type="button"
              onClick={onGoToStart}
              className="inline-flex h-11 items-center gap-2 rounded-full border border-white/[0.14] bg-white/[0.06] px-5 text-sm font-medium text-[#F5F5FA] transition-colors hover:border-white/30 hover:bg-white/[0.12]"
            >
              <Home className="h-4 w-4 text-cyan-300" />
              <span>Go to Start</span>
            </button>
          </div>
        </div>
      </motion.div>
    );
  }

  return (
    <motion.div
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      className={`mx-auto flex w-full max-w-[1680px] flex-1 flex-col space-y-4 pb-8 ${
        navLayout === "left" ? "pl-[256px] pr-8" : "px-8"
      }`}
    >
      {/* Custom Clips Header */}
      <div className="flex items-center justify-between gap-3 px-1">
        <div className="flex items-center gap-2.5">
          <Scissors className="h-4 w-4 text-cyan-300" />
          <h2 className="text-base font-semibold text-[#F5F5FA]">Custom Clips</h2>
        </div>
      </div>

      {/* Full-Height 2-Column Studio Layout */}
      <div className="grid flex-1 grid-cols-1 items-stretch gap-8 lg:grid-cols-[480px_1fr]">
        {/* Left Column (480px): Audio Status Card + Flex-1 Paste Custom Timestamps */}
        <div className="flex flex-col gap-4">
          {hasAudioLoaded ? (
            <div className="rounded-3xl glass-panel border border-emerald-400/40 bg-emerald-950/15 p-5 shadow-glass">
              <div className="space-y-3">
                <div className="space-y-1.5">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="h-2.5 w-2.5 shrink-0 rounded-full bg-emerald-400 shadow-[0_0_12px_rgba(52,211,153,0.95)]" />
                    <span className="rounded-full border border-emerald-400/40 bg-emerald-500/20 px-2.5 py-0.5 font-mono text-[10px] font-semibold uppercase tracking-wide text-emerald-200">
                      Audio Ready
                    </span>
                    {totalDuration > 0 && (
                      <span className="ml-auto shrink-0 rounded-full border border-white/[0.12] bg-black/35 px-2.5 py-0.5 font-mono text-[11px] font-semibold text-emerald-200">
                        {formatSeconds(totalDuration)}
                      </span>
                    )}
                  </div>
                  <div className="truncate text-sm font-bold text-[#F5F5FA]" title={mediaTitle}>
                    {mediaTitle || "Loaded Audio Track"}
                  </div>
                  <p className="text-xs text-emerald-100/80">
                    Ready for instant preview &amp; clipping
                  </p>
                </div>

                <div className="flex flex-wrap items-center gap-2 pt-1">
                  <button
                    type="button"
                    disabled={isProcessing || attachingSource}
                    onClick={() => void onBrowseLocalSource()}
                    className="inline-flex h-8 flex-1 items-center justify-center gap-1.5 rounded-full border border-white/[0.14] bg-white/[0.06] px-3 text-xs font-medium text-[#F5F5FA] transition-colors hover:border-white/30 hover:bg-white/[0.12] disabled:opacity-45"
                  >
                    <FileAudio className="h-3.5 w-3.5 text-emerald-300" />
                    <span>Switch File</span>
                  </button>
                  <button
                    type="button"
                    onClick={onGoToStorage}
                    className="inline-flex h-8 flex-1 items-center justify-center gap-1.5 rounded-full border border-white/[0.14] bg-white/[0.06] px-3 text-xs font-medium text-[#F5F5FA] transition-colors hover:border-white/30 hover:bg-white/[0.12]"
                  >
                    <FolderOpen className="h-3.5 w-3.5 text-pink-300" />
                    <span>Load from Storage</span>
                  </button>
                </div>
              </div>
            </div>
          ) : (
            <div className="rounded-3xl glass-panel border border-amber-400/40 bg-amber-950/15 p-5 shadow-glass space-y-3">
              <div className="space-y-1.5">
                <div className="flex flex-wrap items-center gap-2">
                  <AlertTriangle className="h-4 w-4 shrink-0 text-amber-300" />
                  <span className="rounded-full border border-amber-400/40 bg-amber-500/20 px-2.5 py-0.5 font-mono text-[10px] font-semibold uppercase tracking-wide text-amber-200">
                    No Audio Selected
                  </span>
                  {hasExportSource && (
                    <span className="rounded-full border border-white/[0.1] bg-white/[0.05] px-2.5 py-0.5 font-mono text-[10px] text-zinc-200">
                      URL Linked
                    </span>
                  )}
                </div>
                <p className="text-xs leading-relaxed text-amber-100/85">
                  Pick a local audio/video file or load a session from Storage before clipping.
                </p>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  disabled={isProcessing || attachingSource}
                  onClick={() => void onBrowseLocalSource()}
                  className="inline-flex h-8 flex-1 items-center justify-center gap-1.5 rounded-full border border-amber-400/35 bg-amber-500/15 px-3 text-xs font-semibold text-amber-100 transition-colors hover:bg-amber-500/25 disabled:opacity-45"
                >
                  <FileAudio className="h-3.5 w-3.5" />
                  <span>Pick File</span>
                </button>
                <button
                  type="button"
                  onClick={onGoToStorage}
                  className="inline-flex h-8 flex-1 items-center justify-center gap-1.5 rounded-full border border-white/[0.14] bg-white/[0.06] px-3 text-xs font-medium text-[#F5F5FA] transition-colors hover:border-white/30 hover:bg-white/[0.12]"
                >
                  <FolderOpen className="h-3.5 w-3.5 text-pink-300" />
                  <span>Load from Storage</span>
                </button>
              </div>

              <div className="flex items-center gap-2 border-t border-amber-400/20 pt-3">
                <div className="relative flex min-w-0 flex-1 items-center">
                  <Link2 className="pointer-events-none absolute left-3 h-3.5 w-3.5 text-zinc-400" />
                  <input
                    type="text"
                    value={sourceInput}
                    disabled={isProcessing || attachingSource}
                    onChange={(e) => setSourceInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") void handleAttachUrl();
                    }}
                    placeholder="Paste YouTube link or path..."
                    className="h-8 w-full rounded-full border border-white/[0.09] bg-black/35 pl-8 pr-3 text-xs text-[#F5F5FA] placeholder:text-zinc-400 focus:border-white/25 focus:outline-none"
                  />
                </div>
                <button
                  type="button"
                  disabled={isProcessing || attachingSource || !sourceInput.trim()}
                  onClick={() => void handleAttachUrl()}
                  className="inline-flex h-8 shrink-0 items-center gap-1.5 rounded-full border border-cyan-400/35 bg-cyan-400/15 px-3.5 text-xs font-semibold text-cyan-100 transition-colors hover:bg-cyan-400/25 disabled:opacity-45 disabled:pointer-events-none"
                >
                  {attachingSource ? <Loader2 className="h-3 w-3 animate-spin" /> : null}
                  <span>Attach</span>
                </button>
              </div>
            </div>
          )}

          {/* Paste Custom Timestamps Box */}
          <div className="flex flex-1 flex-col space-y-3 rounded-3xl glass-panel p-5 shadow-glass">
            <h3 className="text-sm font-semibold text-[#F5F5FA]">Paste Custom Timestamps</h3>

            <textarea
              value={timestampInput}
              onChange={(e) => setTimestampInput(e.target.value)}
              placeholder={`01:15 - 01:58 Insane opening hook\n05:42 - 06:25 Funny reaction\n12:10 Story twist`}
              className="min-h-[280px] w-full flex-1 resize-y rounded-2xl border border-white/[0.09] bg-black/35 p-3.5 font-mono text-xs leading-relaxed text-[#F5F5FA] placeholder:text-zinc-400 focus:border-white/25 focus:outline-none"
            />

            <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
              <button
                type="button"
                disabled={importingTxt}
                onClick={() => void handleImportTxt()}
                className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.12] bg-white/[0.05] px-4 py-2 text-xs font-medium text-[#F5F5FA] transition-colors hover:border-white/25 hover:bg-white/[0.1] disabled:opacity-45"
              >
                {importingTxt ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <FileText className="h-3.5 w-3.5 text-cyan-300" />
                )}
                <span>Import .txt</span>
              </button>

              <button
                type="button"
                disabled={!timestampInput.trim()}
                onClick={handleParseAndAdd}
                className="inline-flex items-center gap-1.5 rounded-full studio-accent-pill px-4 py-2 text-xs font-semibold text-white shadow-[0_0_24px_-6px_rgba(236,72,153,0.7)] transition-transform hover:scale-[1.02] disabled:opacity-45 disabled:pointer-events-none"
              >
                <Plus className="h-3.5 w-3.5" />
                <span>Add Timestamps</span>
              </button>
            </div>
          </div>
        </div>

        {/* Right Column (1fr): Full-Height Carousel or Empty State */}
        <div className="flex min-w-0 flex-col space-y-4">
          {customClips.length === 0 ? (
            <div className="flex flex-1 flex-col items-center justify-center py-4">
              <div className="mx-auto flex min-h-[580px] w-full max-w-[820px] flex-col items-center justify-center rounded-3xl glass-panel px-8 py-12 text-center shadow-glass">
                <Sparkles className="h-9 w-9 text-indigo-300" />
                <h3 className="mt-4 text-lg font-semibold text-[#F5F5FA]">
                  No Custom Clips Added Yet
                </h3>
                <p className="mt-2 max-w-md text-sm leading-relaxed text-zinc-300">
                  Paste timestamps or import a .txt file on the left to preview audio, adjust start/end trims, and export clips.
                </p>
              </div>
            </div>
          ) : (
            <div className="flex flex-1 flex-col space-y-4">
              {/* Compact Batch Bar */}
              <div className="flex flex-wrap items-center justify-between gap-3 rounded-3xl glass-panel px-5 py-3 shadow-glass">
                <div className="flex flex-wrap items-center gap-2.5">
                  <span className="inline-flex items-center gap-1.5 rounded-full border border-indigo-400/30 bg-indigo-500/15 px-3 py-1 font-mono text-[11px] font-semibold text-indigo-200">
                    <Clock className="h-3.5 w-3.5 text-cyan-300" />
                    <span>
                      {customClips.length} Custom Clip{customClips.length === 1 ? "" : "s"}
                    </span>
                  </span>
                  {exportingClipIds.size > 0 && (
                    <span className="rounded-full border border-cyan-400/30 bg-cyan-400/10 px-3 py-1 font-mono text-[11px] text-cyan-200">
                      {exportingClipIds.size} Exporting
                    </span>
                  )}
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    disabled={exportingClipIds.size > 0}
                    onClick={onClearCustomClips}
                    className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.1] bg-white/[0.05] px-3.5 py-1.5 text-xs font-medium text-zinc-300 transition-colors hover:border-rose-400/45 hover:text-rose-300 disabled:opacity-45"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    <span>Clear All</span>
                  </button>
                </div>
              </div>

              {/* Centered Studio Custom Clip Carousel */}
              {(() => {
                const clip = customClips[safeIndex];
                if (!clip) return null;
                const isReviewed = reviewedClipIds.has(clip.id);
                return (
                  <div className="flex flex-1 flex-col items-center justify-center gap-5 py-4">
                    <div className="flex items-center justify-center">
                      <span className="rounded-full border border-white/[0.14] bg-white/[0.06] px-5 py-1.5 font-mono text-lg font-semibold tracking-tight text-white shadow-sm">
                        Clip {safeIndex + 1} of {customClips.length}
                      </span>
                    </div>

                    <div className="flex w-full items-center justify-center gap-6">
                      <button
                        type="button"
                        disabled={customClips.length <= 1}
                        onClick={() => goToIndex(safeIndex - 1, -1)}
                        aria-label="Previous custom clip"
                        title="Previous clip (Left Arrow)"
                        className="flex h-14 w-14 shrink-0 items-center justify-center rounded-full glass-panel text-zinc-200 transition-all hover:scale-105 hover:border-white/30 hover:text-white disabled:opacity-30 disabled:pointer-events-none"
                      >
                        <ChevronLeft className="h-6 w-6" />
                      </button>

                      <div className="w-full max-w-[820px] overflow-hidden">
                        <AnimatePresence mode="wait" initial={false}>
                          <motion.div
                            key={clip.id}
                            initial={{ opacity: 0, x: slideDirection * 42 }}
                            animate={{ opacity: 1, x: 0 }}
                            exit={{ opacity: 0, x: -slideDirection * 42 }}
                            transition={{ duration: 0.18, ease: "easeOut" }}
                            className="w-full"
                          >
                            <ClipCard
                              clip={clip}
                              index={safeIndex}
                              edit={getEdit(clip)}
                              totalDuration={totalDuration}
                              mediaCeiling={mediaCeiling}
                              isProcessing={isProcessing || !hasExportSource}
                              hasAudioLoaded={hasAudioLoaded}
                              showYouTubeButton={showYouTubeButton}
                              thumbnailUrl={thumbnailUrl}
                              thumbnailLoading={thumbnailLoading}
                              showThumbnail={showThumbnail}
                              activePlayingClipId={activePlayingClipId}
                              audioPlaying={audioPlaying}
                              audioPositionSecs={audioPositionSecs}
                              exportingClipIds={exportingClipIds}
                              onDeleteClip={onRemoveCustomClip}
                              cardClassName={
                                isReviewed
                                  ? "border-emerald-400/25 bg-emerald-950/10 hover:border-emerald-400/40"
                                  : "hover:border-white/20"
                              }
                              headerAction={
                                <button
                                  type="button"
                                  onClick={() => onToggleReviewedClip(clip.id)}
                                  title={
                                    isReviewed
                                      ? "Marked as reviewed (click to unmark)"
                                      : "Mark clip as reviewed"
                                  }
                                  className={`inline-flex shrink-0 items-center gap-1 rounded-full border px-2.5 py-1 font-mono text-[10px] font-semibold transition-colors ${
                                    isReviewed
                                      ? "border-emerald-400/45 bg-emerald-500/20 text-emerald-200"
                                      : "border-white/[0.1] bg-white/[0.04] text-zinc-300 hover:border-white/25 hover:text-[#F5F5FA]"
                                  }`}
                                >
                                  {isReviewed ? (
                                    <>
                                      <CheckCircle2 className="h-3 w-3" />
                                      <span>Reviewed</span>
                                    </>
                                  ) : (
                                    <>
                                      <Check className="h-3 w-3" />
                                      <span>Review</span>
                                    </>
                                  )}
                                </button>
                              }
                              onUpdateEdit={onUpdateCustomEdit}
                              onPlayClip={onPlayClip}
                              onPauseAudio={onPauseAudio}
                              onScrubAudio={onScrubAudio}
                              onStepAudio={onStepAudio}
                              onOpenYouTube={onOpenYouTube}
                              onExportClip={onExportClip}
                            />
                          </motion.div>
                        </AnimatePresence>
                      </div>

                      <button
                        type="button"
                        disabled={customClips.length <= 1}
                        onClick={() => goToIndex(safeIndex + 1, 1)}
                        aria-label="Next custom clip"
                        title="Next clip (Right Arrow)"
                        className="flex h-14 w-14 shrink-0 items-center justify-center rounded-full glass-panel text-zinc-200 transition-all hover:scale-105 hover:border-white/30 hover:text-white disabled:opacity-30 disabled:pointer-events-none"
                      >
                        <ChevronRight className="h-6 w-6" />
                      </button>
                    </div>
                  </div>
                );
              })()}
            </div>
          )}
        </div>
      </div>
    </motion.div>
  );
}
