import { useCallback, useEffect, useMemo, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import {
  ArrowRight,
  Check,
  CheckCircle2,
  CheckSquare,
  ChevronLeft,
  ChevronRight,
  Clapperboard,
  Globe,
  Loader2,
  PlusCircle,
  RefreshCw,
  Sparkles,
  Square,
  Trash2,
} from "lucide-react";
import {
  LANGUAGE_MODES,
  isYouTubeUrl,
  type ClipAspectRatio,
  type ClipCandidate,
  type LanguageMode,
  type NavLayout,
  type WebcamCropRect,
  type WebcamPosition,
} from "../types";
import {
  ClipCard,
  type ClipTrimEdit,
} from "./ClipCard";

export type { ClipTrimEdit };

interface AutoClipsViewProps {
  clips: ClipCandidate[];
  totalDuration: number;
  isProcessing: boolean;
  phaseLabel: string;
  progressPct: number;
  statusText: string;
  hasTranscript: boolean;
  hasAudioLoaded: boolean;
  sourceUrl: string | null;
  navLayout?: NavLayout;
  thumbnailUrl?: string | null;
  thumbnailLoading?: boolean;
  showThumbnail?: boolean;
  selectedLanguage: LanguageMode;
  onSelectLanguage: (lang: LanguageMode) => void;
  activePlayingClipId: string | null;
  audioPlaying: boolean;
  audioPositionSecs: number;
  exportingClipIds: Set<string>;
  findingMoreClips: boolean;
  clipsExhausted: boolean;
  reviewedClipIds: Set<string>;
  newlyAddedClipIds: Set<string>;
  clipEdits: Record<string, ClipTrimEdit>;
  onUpdateClipEdit: (clipId: string, patch: Partial<ClipTrimEdit>) => void;
  onToggleReviewedClip: (clipId: string) => void;
  onFindMoreClips: () => void;
  onReprocessAudio: () => void;
  onStopProcessing: () => void;
  onDeleteClips: (clipIds: string[]) => void;
  onGoToCustomClips: () => void;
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
}

export function AutoClipsView({
  clips,
  totalDuration,
  isProcessing,
  phaseLabel,
  progressPct,
  statusText,
  hasTranscript,
  hasAudioLoaded,
  sourceUrl,
  navLayout = "top",
  thumbnailUrl = null,
  thumbnailLoading = false,
  showThumbnail = false,
  selectedLanguage,
  onSelectLanguage,
  activePlayingClipId,
  audioPlaying,
  audioPositionSecs,
  exportingClipIds,
  findingMoreClips,
  clipsExhausted,
  reviewedClipIds,
  newlyAddedClipIds,
  clipEdits,
  onUpdateClipEdit,
  onToggleReviewedClip,
  onFindMoreClips,
  onReprocessAudio,
  onStopProcessing,
  onDeleteClips,
  onGoToCustomClips,
  onPlayClip,
  onPauseAudio,
  onScrubAudio,
  onStepAudio,
  onOpenYouTube,
  onExportClip,
}: AutoClipsViewProps) {
  const [selectedClipIds, setSelectedClipIds] = useState<Set<string>>(() => new Set());
  const [activeIndex, setActiveIndex] = useState(0);
  const [slideDirection, setSlideDirection] = useState<1 | -1>(1);
  const showYouTubeButton = isYouTubeUrl(sourceUrl);

  const safeIndex = clips.length > 0 ? Math.min(activeIndex, clips.length - 1) : 0;

  useEffect(() => {
    if (clips.length === 0 && activeIndex !== 0) {
      setActiveIndex(0);
    } else if (clips.length > 0 && activeIndex >= clips.length) {
      setActiveIndex(clips.length - 1);
    }
  }, [clips.length, activeIndex]);

  const goToIndex = useCallback(
    (nextIdx: number, dir: 1 | -1) => {
      if (clips.length <= 1) return;
      const clamped = (nextIdx + clips.length) % clips.length;
      if (clamped === safeIndex) return;
      onPauseAudio();
      setSlideDirection(dir);
      setActiveIndex(clamped);
    },
    [clips.length, safeIndex, onPauseAudio]
  );

  useEffect(() => {
    if (clips.length <= 1) return;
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
  }, [clips.length, safeIndex, goToIndex]);

  const validSelectedIds = useMemo(() => {
    const existing = new Set(clips.map((c) => c.id));
    const filtered = new Set<string>();
    for (const id of selectedClipIds) {
      if (existing.has(id)) filtered.add(id);
    }
    return filtered;
  }, [clips, selectedClipIds]);

  const allSelected = clips.length > 0 && validSelectedIds.size === clips.length;

  const handleToggleSelectClip = (clipId: string) => {
    setSelectedClipIds((prev) => {
      const next = new Set(prev);
      if (next.has(clipId)) {
        next.delete(clipId);
      } else {
        next.add(clipId);
      }
      return next;
    });
  };

  const handleToggleSelectAll = () => {
    if (allSelected) {
      setSelectedClipIds(new Set());
    } else {
      setSelectedClipIds(new Set(clips.map((c) => c.id)));
    }
  };

  const handleMassDelete = () => {
    if (validSelectedIds.size === 0) return;
    const ids = Array.from(validSelectedIds);
    setSelectedClipIds(new Set());
    onDeleteClips(ids);
  };

  const handleDeleteSingle = (clipId: string) => {
    setSelectedClipIds((prev) => {
      if (!prev.has(clipId)) return prev;
      const next = new Set(prev);
      next.delete(clipId);
      return next;
    });
    onDeleteClips([clipId]);
  };

  const getEdit = (clip: ClipCandidate): ClipTrimEdit =>
    clipEdits[clip.id] ?? { startDelta: 0, endDelta: 0, aspectRatio: "9:16" };

  const isCompactNav = navLayout === "left";
  const pillHeight = isCompactNav ? "h-10" : "h-11";
  const pillPad = isCompactNav ? "px-3 text-[13px]" : "px-4 text-sm";

  const renderReprocessControls = () => (
    <div className="inline-flex shrink-0 flex-nowrap items-center gap-1 rounded-full border border-white/[0.1] bg-black/35 p-1">
      <div
        className={`inline-flex shrink-0 items-center gap-1.5 ${
          isCompactNav ? "h-8 pl-2.5 pr-1" : "h-9 pl-3 pr-1.5"
        }`}
      >
        <Globe className="h-4 w-4 shrink-0 text-zinc-300" />
        <select
          aria-label="Language for reprocess"
          disabled={isProcessing}
          value={selectedLanguage}
          onChange={(e) => onSelectLanguage(e.target.value as LanguageMode)}
          className={`cursor-pointer whitespace-nowrap bg-transparent font-medium text-[#F5F5FA] focus:outline-none disabled:opacity-50 ${
            isCompactNav ? "text-[13px]" : "text-sm"
          }`}
        >
          {LANGUAGE_MODES.map((lang) => (
            <option key={lang.id} value={lang.id} className="bg-[#0F0F16] text-[#F5F5FA]">
              {lang.label}
            </option>
          ))}
        </select>
      </div>

      <button
        type="button"
        disabled={isProcessing || !hasAudioLoaded}
        onClick={onReprocessAudio}
        title={
          hasAudioLoaded
            ? "Re-run Whisper transcription & clip detection on the loaded audio"
            : "No cached audio loaded in this session"
        }
        className={`inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full border border-white/[0.14] bg-white/[0.08] font-medium text-[#F5F5FA] transition-colors hover:bg-white/[0.16] disabled:opacity-45 disabled:pointer-events-none ${
          isCompactNav ? "h-8 px-3 text-[13px]" : "h-9 px-4 text-sm"
        }`}
      >
        <RefreshCw className={`h-3.5 w-3.5 shrink-0 ${isProcessing ? "animate-spin" : ""}`} />
        <span>Reprocess Audio</span>
      </button>
    </div>
  );

  const renderProcessingBanner = () =>
    isProcessing ? (
      <div className="rounded-3xl glass-panel p-4 shadow-glass">
        <div className="flex items-center justify-between gap-3">
          <div className="flex items-center gap-2 min-w-0">
            <Loader2 className="h-4 w-4 shrink-0 animate-spin text-white" />
            <span className="truncate text-xs font-semibold text-[#F5F5FA]">
              {phaseLabel || "Reprocessing Audio"}
            </span>
          </div>
          <div className="flex items-center gap-2.5 shrink-0">
            <span className="font-mono text-xs font-semibold text-white">
              {Math.min(100, Math.max(0, progressPct)).toFixed(1)}%
            </span>
            <button
              type="button"
              onClick={onStopProcessing}
              className="inline-flex items-center gap-1 rounded-full bg-rose-500/90 px-3 py-1 text-[11px] font-semibold text-white hover:bg-rose-500"
            >
              <Square className="h-2.5 w-2.5 fill-current" />
              <span>Stop</span>
            </button>
          </div>
        </div>
        {statusText && (
          <p className="mt-1.5 truncate text-[11px] text-zinc-300">{statusText}</p>
        )}
        <div className="mt-2.5 h-1.5 w-full overflow-hidden rounded-full bg-white/[0.08]">
          <div
            className="h-full rounded-full bg-white transition-[width] duration-200"
            style={{ width: `${Math.max(2, Math.min(100, progressPct))}%` }}
          />
        </div>
      </div>
    ) : null;

  const wideClearance = navLayout === "left" ? "pl-[256px] pr-8" : "px-6";
  const centeredCarouselClearance =
    navLayout === "left" ? "pl-[256px] pr-8 min-[1500px]:px-8" : "px-8";
  const centeredEmptyClearance =
    navLayout === "left" ? "pl-[256px] pr-8 min-[1280px]:px-6" : "px-6";

  if (clips.length === 0) {
    return (
      <div className="flex flex-1 min-h-[calc(100vh-6rem)] w-full flex-col">
        {isProcessing && <div className={wideClearance}>{renderProcessingBanner()}</div>}
        <div
          className={`flex flex-1 w-full items-center justify-center ${centeredEmptyClearance}`}
        >
          <div className="mx-auto flex w-full max-w-xl flex-col items-center justify-center rounded-3xl glass-panel px-8 py-14 text-center shadow-glass">
          {isProcessing ? (
            <>
              <Loader2 className="h-8 w-8 animate-spin text-cyan-300" />
              <h3 className="mt-4 text-base font-semibold text-[#F5F5FA]">
                Analyzing Script &amp; Key Moments...
              </h3>
              <p className="mt-1.5 max-w-md text-xs text-zinc-300">
                Transcript flow, hooks, story arcs, and audio energy combine automatically once transcription completes.
              </p>
            </>
          ) : hasTranscript ? (
            <>
              <Clapperboard className="h-8 w-8 text-indigo-300" />
              <h3 className="mt-3 text-base font-semibold text-[#F5F5FA]">No Clips Generated Yet</h3>
              <p className="mt-1.5 max-w-md text-xs text-zinc-300">
                Scan the transcript script to discover clips, or pick your own moments in Custom Clips.
              </p>
              <div className="mt-5 flex flex-wrap items-center justify-center gap-2.5">
                <button
                  type="button"
                  disabled={findingMoreClips}
                  onClick={onFindMoreClips}
                  className="inline-flex items-center gap-2 rounded-full studio-accent-pill px-5 py-2 text-xs font-semibold text-white shadow-[0_0_24px_-6px_rgba(236,72,153,0.7)] transition-transform hover:scale-[1.02] disabled:opacity-50"
                >
                  {findingMoreClips ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Sparkles className="h-3.5 w-3.5" />
                  )}
                  <span>{findingMoreClips ? "Scanning Script..." : "Find Clips from Script"}</span>
                </button>
                <button
                  type="button"
                  onClick={onGoToCustomClips}
                  className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.14] bg-white/[0.06] px-4 py-2 text-xs font-semibold text-[#F5F5FA] transition-colors hover:bg-white/[0.12]"
                >
                  <span>Go to Custom Clips</span>
                  <ArrowRight className="h-3.5 w-3.5" />
                </button>
                {hasAudioLoaded && renderReprocessControls()}
              </div>
            </>
          ) : (
            <>
              <Clapperboard className="h-8 w-8 text-indigo-300" />
              <h3 className="mt-3 text-base font-semibold text-[#F5F5FA]">No Auto-Clips Generated Yet</h3>
              <p className="mt-1.5 max-w-md text-xs text-zinc-300">
                Transcribe a video or audio file to automatically detect script-driven clip candidates.
              </p>
              {hasAudioLoaded && (
                <div className="mt-5 flex flex-wrap items-center justify-center gap-2.5">
                  {renderReprocessControls()}
                </div>
              )}
            </>
          )}
          </div>
        </div>
      </div>
    );
  }

  const mediaCeiling =
    totalDuration > 0
      ? totalDuration
      : clips.reduce((m, c) => Math.max(m, c.end_sec), 0) + 60;
  const reviewedCount = clips.filter((c) => reviewedClipIds.has(c.id)).length;

  return (
    <div className="flex flex-1 flex-col space-y-4">
      <div className={`mx-auto w-full max-w-[1720px] space-y-4 ${wideClearance}`}>
        {renderProcessingBanner()}

        {/* Single-Row Top Toolbar: Left Stats/Select | Centered Find More Clips | Right Reprocess/Export */}
        <div
          className={`flex w-full flex-nowrap items-center justify-between rounded-3xl glass-panel shadow-glass ${
            isCompactNav ? "gap-2 px-4 py-3" : "gap-3 px-6 py-4"
          }`}
        >
        {/* Left Zone */}
        <div
          className={`flex shrink-0 flex-nowrap items-center ${
            isCompactNav ? "gap-1.5" : "gap-2.5"
          }`}
        >
          <span
            className={`inline-flex ${pillHeight} shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full border border-indigo-400/30 bg-indigo-500/15 ${pillPad} font-medium tabular-nums text-indigo-200`}
          >
            <Sparkles className="h-4 w-4 shrink-0 text-cyan-300" />
            <span>{clips.length} Clips Found</span>
          </span>
          <span
            className={`inline-flex ${pillHeight} shrink-0 items-center whitespace-nowrap rounded-full border border-white/[0.08] bg-white/[0.04] ${pillPad} font-medium tabular-nums text-zinc-300`}
          >
            {reviewedCount}/{clips.length} Reviewed
          </span>

          <button
            type="button"
            disabled={isProcessing}
            onClick={handleToggleSelectAll}
            className={`inline-flex ${pillHeight} shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full border ${pillPad} font-medium transition-colors disabled:opacity-45 disabled:pointer-events-none ${
              allSelected
                ? "border-white/40 bg-white text-[#0A0A0F]"
                : "border-white/[0.12] bg-white/[0.05] text-[#F5F5FA] hover:bg-white/[0.1]"
            }`}
          >
            <CheckSquare className="h-4 w-4 shrink-0" />
            <span>{allSelected ? "Deselect All" : "Select All"}</span>
          </button>

          {validSelectedIds.size > 0 && (
            <button
              type="button"
              disabled={isProcessing}
              onClick={handleMassDelete}
              className={`inline-flex ${pillHeight} shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full border border-rose-400/45 bg-rose-500/20 ${pillPad} font-semibold tabular-nums text-rose-200 transition-colors hover:bg-rose-500/30 disabled:opacity-45 disabled:pointer-events-none`}
            >
              <Trash2 className="h-4 w-4 shrink-0" />
              <span>Delete ({validSelectedIds.size})</span>
            </button>
          )}

          {exportingClipIds.size > 0 && (
            <span
              className={`inline-flex ${pillHeight} shrink-0 items-center whitespace-nowrap rounded-full border border-cyan-400/30 bg-cyan-400/10 ${pillPad} font-medium tabular-nums text-cyan-200`}
            >
              {exportingClipIds.size} Exporting
            </span>
          )}
        </div>

        {/* Center Zone: Visually Centered Find More Clips */}
        <div className="mx-auto flex shrink-0 items-center justify-center">
          <button
            type="button"
            disabled={isProcessing || findingMoreClips || clipsExhausted || !hasTranscript}
            onClick={onFindMoreClips}
            title={
              clipsExhausted
                ? "No more strong clip moments found in this video"
                : "Analyze remaining script sections for additional strong clips"
            }
            className={`inline-flex ${pillHeight} shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full border border-cyan-400/40 bg-cyan-400/15 font-semibold text-cyan-100 shadow-sm transition-all hover:bg-cyan-400/25 disabled:opacity-45 disabled:pointer-events-none ${
              isCompactNav ? "px-4 text-[13px]" : "px-6 text-sm"
            }`}
          >
            {findingMoreClips ? (
              <Loader2 className="h-4 w-4 shrink-0 animate-spin" />
            ) : (
              <PlusCircle className="h-4 w-4 shrink-0" />
            )}
            <span>
              {findingMoreClips
                ? "Scanning Script..."
                : clipsExhausted
                  ? "No More Clips"
                  : "Find More Clips"}
            </span>
          </button>
        </div>

        {/* Right Zone */}
        <div
          className={`flex shrink-0 flex-nowrap items-center ${
            isCompactNav ? "gap-1.5" : "gap-2.5"
          }`}
        >
          {renderReprocessControls()}
        </div>
      </div>

        {/* Helpful End-of-Clips Guidance when Exhausted */}
        {clipsExhausted && (
          <div className="mx-auto flex max-w-2xl flex-wrap items-center justify-between gap-3 rounded-3xl glass-panel border border-white/[0.12] px-5 py-3.5 shadow-glass">
            <p className="text-xs text-zinc-200">
              No more strong clip moments could be found in this video. Want to pick your own moments?
            </p>
            <button
              type="button"
              onClick={onGoToCustomClips}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-full studio-accent-pill px-4 py-1.5 text-xs font-semibold text-white transition-transform hover:scale-[1.02]"
            >
              <span>Go to Custom Clips</span>
              <ArrowRight className="h-3.5 w-3.5" />
            </button>
          </div>
        )}
      </div>

      {/* Single Centered Studio Clip Carousel */}
      {(() => {
        const clip = clips[safeIndex];
        if (!clip) return null;
        const isReviewed = reviewedClipIds.has(clip.id);
        return (
          <div
            className={`flex flex-1 flex-col items-center justify-center gap-5 py-6 ${centeredCarouselClearance}`}
          >
            <div className="flex items-center justify-center">
              <span className="rounded-full border border-white/[0.14] bg-white/[0.06] px-5 py-1.5 font-mono text-lg font-semibold tracking-tight text-white shadow-sm">
                Clip {safeIndex + 1} of {clips.length}
              </span>
            </div>

            <div className="flex w-full items-center justify-center gap-6">
              <button
                type="button"
                disabled={clips.length <= 1}
                onClick={() => goToIndex(safeIndex - 1, -1)}
                aria-label="Previous clip"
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
                      isProcessing={isProcessing}
                      hasAudioLoaded={hasAudioLoaded}
                      showYouTubeButton={showYouTubeButton}
                      thumbnailUrl={thumbnailUrl}
                      thumbnailLoading={thumbnailLoading}
                      showThumbnail={showThumbnail}
                      activePlayingClipId={activePlayingClipId}
                      audioPlaying={audioPlaying}
                      audioPositionSecs={audioPositionSecs}
                      exportingClipIds={exportingClipIds}
                      isNew={newlyAddedClipIds.has(clip.id)}
                      selectable={!isProcessing}
                      selected={validSelectedIds.has(clip.id)}
                      onToggleSelect={handleToggleSelectClip}
                      onDeleteClip={handleDeleteSingle}
                      cardClassName={
                        isReviewed
                          ? "border-emerald-400/25 bg-emerald-950/10 hover:border-emerald-400/40"
                          : "hover:border-white/20"
                      }
                      headerAction={
                        <button
                          type="button"
                          onClick={() => onToggleReviewedClip(clip.id)}
                          title={isReviewed ? "Marked as reviewed (click to unmark)" : "Mark clip as reviewed"}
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
                      onUpdateEdit={onUpdateClipEdit}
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
                disabled={clips.length <= 1}
                onClick={() => goToIndex(safeIndex + 1, 1)}
                aria-label="Next clip"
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
  );
}
