import type { ReactNode } from "react";
import {
  Check,
  Clapperboard,
  Clock,
  ExternalLink,
  Loader2,
  Pause,
  Play,
  RotateCcw,
  RotateCw,
  Scissors,
  Subtitles,
  Trash2,
} from "lucide-react";
import {
  formatSeconds,
  type ClipAspectRatio,
  type ClipCandidate,
  type WebcamCropRect,
  type WebcamPosition,
} from "../types";

export interface ClipTrimEdit {
  startDelta: number; // -60.0 to +60.0
  endDelta: number; // -60.0 up to dynamic maxEndOffset
  aspectRatio: ClipAspectRatio;
  webcamPosition?: WebcamPosition;
  webcamCrop?: WebcamCropRect;
  burnCaptions?: boolean;
}

const ASPECT_OPTIONS: { value: ClipAspectRatio; label: string; title?: string }[] = [
  { value: "16:9", label: "16:9" },
  { value: "9:16", label: "9:16" },
  {
    value: "9:16+cam",
    label: "9:16 with Cam",
    title: "9:16 Short: place your webcam crop on top + gameplay below",
  },
  { value: "1:1", label: "1:1" },
];

export function computeTrimmedBounds(
  clip: ClipCandidate,
  edit: ClipTrimEdit,
  totalDuration: number
) {
  const maxEnd =
    totalDuration > 0
      ? totalDuration
      : Math.max(clip.end_sec + edit.endDelta + 60, clip.end_sec + 600);
  let startSec = Math.max(0, clip.start_sec + edit.startDelta);
  let endSec = Math.min(maxEnd, clip.end_sec + edit.endDelta);
  if (endSec - startSec < 1) {
    endSec = Math.min(maxEnd, startSec + 1);
    startSec = Math.max(0, endSec - 1);
  }
  return {
    startSec,
    endSec,
    durationSec: Math.max(1, endSec - startSec),
  };
}

function formatTrimOffset(delta: number): string {
  const rounded = Math.round(delta);
  return rounded >= 0 ? `+${rounded}s` : `${rounded}s`;
}

interface ClipCardProps {
  clip: ClipCandidate;
  index: number;
  edit: ClipTrimEdit;
  totalDuration: number;
  mediaCeiling: number;
  isProcessing: boolean;
  hasAudioLoaded: boolean;
  showYouTubeButton: boolean;
  thumbnailUrl?: string | null;
  thumbnailLoading?: boolean;
  showThumbnail?: boolean;
  activePlayingClipId: string | null;
  audioPlaying: boolean;
  audioPositionSecs: number;
  exportingClipIds: Set<string>;
  isNew?: boolean;
  selectable?: boolean;
  selected?: boolean;
  cardClassName?: string;
  headerAction?: ReactNode;
  onToggleSelect?: (clipId: string) => void;
  onDeleteClip?: (clipId: string) => void;
  onUpdateEdit: (clipId: string, patch: Partial<ClipTrimEdit>) => void;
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

export function ClipCard({
  clip,
  index,
  edit,
  totalDuration,
  mediaCeiling,
  isProcessing,
  hasAudioLoaded,
  showYouTubeButton,
  thumbnailUrl = null,
  thumbnailLoading = false,
  showThumbnail = false,
  activePlayingClipId,
  audioPlaying,
  audioPositionSecs,
  exportingClipIds,
  selectable = false,
  selected = false,
  cardClassName = "hover:border-white/20",
  headerAction,
  onToggleSelect,
  onDeleteClip,
  onUpdateEdit,
  onPlayClip,
  onPauseAudio,
  onScrubAudio,
  onStepAudio,
  onOpenYouTube,
  onExportClip,
}: ClipCardProps) {
  const { startSec, endSec, durationSec } = computeTrimmedBounds(clip, edit, totalDuration);
  const isExportingThis = exportingClipIds.has(clip.id);
  const isActiveCard = activePlayingClipId === clip.id;
  const isThisPlaying = isActiveCard && audioPlaying;
  const cardCurrentSec = isActiveCard ? audioPositionSecs : startSec;
  const isTrimmed = edit.startDelta !== 0 || edit.endDelta !== 0;
  const burnCaptions = edit.burnCaptions ?? false;

  const minStartDelta = Math.round(-clip.start_sec);
  const maxStartDelta = Math.max(
    minStartDelta,
    Math.floor(clip.end_sec + edit.endDelta - 1 - clip.start_sec)
  );
  const clampStartOffset = (nextRaw: number): number =>
    Math.max(minStartDelta, Math.min(maxStartDelta, Math.round(nextRaw)));

  const startMin = Math.max(
    minStartDelta,
    Math.min(-60, Math.floor((edit.startDelta - 30) / 60) * 60)
  );
  const startMaxRaw = Math.min(
    maxStartDelta,
    Math.max(60, Math.ceil((edit.startDelta + 30) / 60) * 60)
  );
  const startMax = Math.max(startMin + 1, startMaxRaw);
  const startClampedVal = clampStartOffset(edit.startDelta);
  const startSliderPct = Math.min(
    100,
    Math.max(0, ((startClampedVal - startMin) / Math.max(1, startMax - startMin)) * 100)
  );

  const minEndDelta = Math.min(
    0,
    Math.ceil(clip.start_sec + edit.startDelta + 1 - clip.end_sec)
  );
  const maxEndDelta =
    totalDuration > 0
      ? Math.max(0, Math.floor(totalDuration - clip.end_sec))
      : Math.max(600, Math.ceil((edit.endDelta + 300) / 60) * 60);
  const clampEndOffset = (nextRaw: number): number =>
    Math.max(minEndDelta, Math.min(maxEndDelta, Math.round(nextRaw)));

  const endMin = Math.max(
    minEndDelta,
    Math.min(-60, Math.floor((edit.endDelta - 30) / 60) * 60)
  );
  const endMaxRaw = Math.min(
    maxEndDelta,
    Math.max(60, Math.ceil((edit.endDelta + 30) / 60) * 60)
  );
  const endMax = Math.max(endMin + 1, endMaxRaw);
  const endClampedVal = clampEndOffset(edit.endDelta);
  const endSliderPct = Math.min(
    100,
    Math.max(0, ((endClampedVal - endMin) / Math.max(1, endMax - endMin)) * 100)
  );

  const extendEndBy = (extraSecs: number) => {
    const nextEnd = clampEndOffset(edit.endDelta + extraSecs);
    onUpdateEdit(clip.id, { endDelta: nextEnd });
  };

  return (
    <div
      className={`mx-auto flex min-h-[580px] w-full max-w-[820px] flex-col justify-between gap-6 rounded-3xl glass-panel p-8 shadow-glass transition-colors ${
        selected ? "border-white/40 bg-white/[0.05]" : cardClassName
      }`}
    >
      <div className="space-y-5">
        {/* Minimal Top Header: Checkbox + #Index on left, Review + Delete on right */}
        <div>
          <div className="flex items-center justify-between gap-3">
            <div className="flex items-center gap-2.5">
              {selectable && onToggleSelect && (
                <button
                  type="button"
                  onClick={() => onToggleSelect(clip.id)}
                  aria-label={selected ? `Deselect clip #${index + 1}` : `Select clip #${index + 1}`}
                  title={selected ? "Deselect clip" : "Select clip for bulk action"}
                  className={`flex h-5 w-5 shrink-0 items-center justify-center rounded border transition-colors ${
                    selected
                      ? "border-white bg-white text-[#0A0A0F]"
                      : "border-white/30 bg-white/[0.04] text-transparent hover:border-white/60"
                  }`}
                >
                  <Check className="h-3.5 w-3.5 stroke-[3]" />
                </button>
              )}
              <span className="font-mono text-sm font-semibold uppercase tracking-wider text-zinc-400">
                #{index + 1}
              </span>
            </div>

            <div className="flex shrink-0 items-center gap-2">
              {headerAction}
              {onDeleteClip && (
                <button
                  type="button"
                  disabled={isProcessing}
                  onClick={() => onDeleteClip(clip.id)}
                  title="Delete this clip"
                  aria-label={`Delete clip #${index + 1}`}
                  className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full border border-white/[0.1] bg-white/[0.04] text-zinc-400 transition-colors hover:border-rose-400/50 hover:bg-rose-500/15 hover:text-rose-300 disabled:opacity-40 disabled:pointer-events-none"
                >
                  <Trash2 className="h-4 w-4" />
                </button>
              )}
            </div>
          </div>

          {showThumbnail && (thumbnailUrl || thumbnailLoading) ? (
            <div className="mt-3 flex items-center gap-4">
              {thumbnailUrl ? (
                <img
                  src={thumbnailUrl}
                  alt={clip.title}
                  loading="lazy"
                  className="h-14 w-24 shrink-0 rounded-xl border border-white/10 object-cover shadow-sm"
                />
              ) : (
                <div
                  aria-hidden
                  className="h-14 w-24 shrink-0 animate-pulse rounded-xl border border-white/10 bg-white/[0.06]"
                />
              )}
              <h3 className="min-w-0 flex-1 line-clamp-2 text-2xl font-semibold leading-snug text-[#F5F5FA]">
                {clip.title}
              </h3>
            </div>
          ) : (
            <h3 className="mt-3 line-clamp-2 text-2xl font-semibold leading-snug text-[#F5F5FA]">
              {clip.title}
            </h3>
          )}
        </div>

        {/* Audio Transport Block */}
        {hasAudioLoaded && (
          <div className="space-y-3.5 rounded-2xl border border-white/[0.08] bg-black/35 px-5 py-4">
            <div className="flex items-center justify-center gap-3">
              <button
                type="button"
                onClick={() => onStepAudio(clip.id, -5, startSec)}
                title="Rewind 5 seconds"
                className="inline-flex h-11 items-center gap-1.5 rounded-full border border-white/[0.12] bg-white/[0.05] px-4 font-mono text-xs font-medium text-zinc-200 transition-colors hover:border-white/25 hover:bg-white/[0.1] hover:text-white"
              >
                <RotateCcw className="h-3.5 w-3.5" />
                <span>-5s</span>
              </button>

              <button
                type="button"
                onClick={() =>
                  isThisPlaying ? onPauseAudio() : onPlayClip(clip.id, startSec, endSec)
                }
                title={isThisPlaying ? "Pause" : "Play clip preview"}
                className="inline-flex h-11 items-center gap-2 rounded-full bg-white px-7 text-sm font-semibold text-[#0A0A0F] shadow-sm transition-colors hover:bg-zinc-200"
              >
                {isThisPlaying ? (
                  <>
                    <Pause className="h-4 w-4 fill-current" />
                    <span>Pause</span>
                  </>
                ) : (
                  <>
                    <Play className="h-4 w-4 fill-current" />
                    <span>Play</span>
                  </>
                )}
              </button>

              <button
                type="button"
                onClick={() => onStepAudio(clip.id, 5, startSec)}
                title="Forward 5 seconds"
                className="inline-flex h-11 items-center gap-1.5 rounded-full border border-white/[0.12] bg-white/[0.05] px-4 font-mono text-xs font-medium text-zinc-200 transition-colors hover:border-white/25 hover:bg-white/[0.1] hover:text-white"
              >
                <span>+5s</span>
                <RotateCw className="h-3.5 w-3.5" />
              </button>
            </div>

            <div className="space-y-2">
              <div className="flex items-center justify-between font-mono text-xs">
                <span className="text-zinc-400">Preview</span>
                <span className="font-semibold text-white">
                  {formatSeconds(cardCurrentSec)} / {formatSeconds(endSec)}
                </span>
              </div>

              {(() => {
                const ceil = Math.max(1, mediaCeiling);
                const val = Math.min(ceil, Math.max(0, cardCurrentSec));
                const pct = Math.min(100, Math.max(0, (val / ceil) * 100));
                return (
                  <input
                    type="range"
                    min={0}
                    max={ceil}
                    step={0.5}
                    value={val}
                    onChange={(e) => onScrubAudio(clip.id, parseFloat(e.target.value))}
                    aria-label="Clip audio scrub bar"
                    style={{
                      background: `linear-gradient(to right, #ffffff ${pct}%, rgba(255,255,255,0.2) ${pct}%)`,
                    }}
                    className="mono-slider-lg h-2.5 w-full rounded-full"
                  />
                );
              })()}
            </div>
          </div>
        )}

        {/* Spacious Stacked Start & End Trim Controls + Quick Extra Time */}
        <div className="space-y-4 rounded-2xl border border-white/[0.08] bg-black/30 p-5">
          <div className="flex flex-wrap items-center justify-between gap-2 font-mono text-xs">
            <span className="inline-flex items-center gap-2 text-sm font-medium text-zinc-200">
              <Scissors className="h-4 w-4 text-white/80" />
              <span>
                {formatSeconds(startSec)} → {formatSeconds(endSec)}
              </span>
            </span>

            <span className="rounded-full bg-white/[0.1] px-3.5 py-1 text-xs font-semibold text-white">
              {formatSeconds(durationSec)} ({durationSec.toFixed(1)}s)
            </span>
          </div>

          <div className="space-y-3.5">
            {/* Start Trim Row (Unlimited Media Bounds) */}
            <div className="space-y-1.5">
              <div className="flex items-center justify-between text-xs tabular-nums">
                <span className="font-medium text-zinc-300">Start Trim</span>
                <span className="rounded-full border border-white/[0.1] bg-white/[0.05] px-2.5 py-0.5 text-[11px] font-semibold text-white">
                  {formatTrimOffset(edit.startDelta)}
                </span>
              </div>
              <div className="flex items-center gap-2.5">
                <button
                  type="button"
                  onClick={() =>
                    onUpdateEdit(clip.id, { startDelta: clampStartOffset(edit.startDelta - 5) })
                  }
                  className="h-7 shrink-0 rounded-full border border-white/[0.12] bg-white/[0.05] px-2.5 text-[11px] font-medium tabular-nums text-zinc-300 transition-colors hover:border-white/25 hover:text-white"
                >
                  -5s
                </button>
                <input
                  type="range"
                  min={startMin}
                  max={startMax}
                  step={1}
                  value={startClampedVal}
                  onChange={(e) =>
                    onUpdateEdit(clip.id, {
                      startDelta: clampStartOffset(parseFloat(e.target.value)),
                    })
                  }
                  aria-label="Start trim slider"
                  style={{
                    background: `linear-gradient(to right, #ffffff ${startSliderPct}%, rgba(255,255,255,0.2) ${startSliderPct}%)`,
                  }}
                  className="mono-slider-lg h-2.5 flex-1 rounded-full"
                />
                <button
                  type="button"
                  onClick={() =>
                    onUpdateEdit(clip.id, { startDelta: clampStartOffset(edit.startDelta + 5) })
                  }
                  className="h-7 shrink-0 rounded-full border border-white/[0.12] bg-white/[0.05] px-2.5 text-[11px] font-medium tabular-nums text-zinc-300 transition-colors hover:border-white/25 hover:text-white"
                >
                  +5s
                </button>
              </div>
            </div>

            {/* End Trim Row (Unlimited Media Bounds) */}
            <div className="space-y-1.5">
              <div className="flex items-center justify-between text-xs tabular-nums">
                <span className="font-medium text-zinc-300">End Trim</span>
                <span className="rounded-full border border-white/[0.1] bg-white/[0.05] px-2.5 py-0.5 text-[11px] font-semibold text-white">
                  {formatTrimOffset(edit.endDelta)}
                </span>
              </div>
              <div className="flex items-center gap-2.5">
                <button
                  type="button"
                  onClick={() =>
                    onUpdateEdit(clip.id, { endDelta: clampEndOffset(edit.endDelta - 5) })
                  }
                  className="h-7 shrink-0 rounded-full border border-white/[0.12] bg-white/[0.05] px-2.5 text-[11px] font-medium tabular-nums text-zinc-300 transition-colors hover:border-white/25 hover:text-white"
                >
                  -5s
                </button>
                <input
                  type="range"
                  min={endMin}
                  max={endMax}
                  step={1}
                  value={endClampedVal}
                  onChange={(e) =>
                    onUpdateEdit(clip.id, {
                      endDelta: clampEndOffset(parseFloat(e.target.value)),
                    })
                  }
                  aria-label="End trim slider"
                  style={{
                    background: `linear-gradient(to right, #ffffff ${endSliderPct}%, rgba(255,255,255,0.2) ${endSliderPct}%)`,
                  }}
                  className="mono-slider-lg h-2.5 flex-1 rounded-full"
                />
                <button
                  type="button"
                  onClick={() =>
                    onUpdateEdit(clip.id, { endDelta: clampEndOffset(edit.endDelta + 5) })
                  }
                  className="h-7 shrink-0 rounded-full border border-white/[0.12] bg-white/[0.05] px-2.5 text-[11px] font-medium tabular-nums text-zinc-300 transition-colors hover:border-white/25 hover:text-white"
                >
                  +5s
                </button>
              </div>
            </div>

            {/* Add Extra Time Preset Row */}
            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-white/[0.07] pt-3">
              <span className="inline-flex items-center gap-1.5 text-xs font-medium text-zinc-300">
                <Clock className="h-3.5 w-3.5 text-zinc-400" />
                <span>Add Extra Time</span>
              </span>

              <div className="flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => extendEndBy(30)}
                  className="h-7 rounded-full border border-white/[0.12] bg-white/[0.06] px-3 font-mono text-[11px] font-semibold text-zinc-200 transition-colors hover:border-white/30 hover:bg-white/[0.14] hover:text-white"
                >
                  +30s
                </button>
                <button
                  type="button"
                  onClick={() => extendEndBy(60)}
                  className="h-7 rounded-full border border-white/[0.12] bg-white/[0.06] px-3 font-mono text-[11px] font-semibold text-zinc-200 transition-colors hover:border-white/30 hover:bg-white/[0.14] hover:text-white"
                >
                  +1m
                </button>
                <button
                  type="button"
                  onClick={() => extendEndBy(120)}
                  className="h-7 rounded-full border border-white/[0.12] bg-white/[0.06] px-3 font-mono text-[11px] font-semibold text-zinc-200 transition-colors hover:border-white/30 hover:bg-white/[0.14] hover:text-white"
                >
                  +2m
                </button>
                {isTrimmed && (
                  <button
                    type="button"
                    onClick={() => onUpdateEdit(clip.id, { startDelta: 0, endDelta: 0 })}
                    className="ml-1 h-7 rounded-full border border-white/[0.1] bg-black/30 px-3 text-[11px] font-medium text-zinc-300 transition-colors hover:border-white/25 hover:text-white"
                  >
                    Reset
                  </button>
                )}
              </div>
            </div>
          </div>
        </div>
      </div>

      {/* Footer Controls: Aspect Ratio Toggle + Watch on YouTube + Clip It */}
      <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
        <div className="flex flex-wrap items-center rounded-full border border-white/[0.09] bg-black/35 p-1">
          {ASPECT_OPTIONS.map((opt) => (
            <button
              key={opt.value}
              type="button"
              title={opt.title}
              onClick={() => onUpdateEdit(clip.id, { aspectRatio: opt.value })}
              className={`rounded-full px-3 py-1.5 font-mono text-xs font-medium transition-colors ${
                edit.aspectRatio === opt.value
                  ? "bg-white/[0.15] text-[#F5F5FA]"
                  : "text-zinc-300 hover:text-[#F5F5FA]"
              }`}
            >
              {opt.label}
            </button>
          ))}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            role="switch"
            aria-checked={burnCaptions}
            onClick={() => onUpdateEdit(clip.id, { burnCaptions: !burnCaptions })}
            title={
              burnCaptions
                ? "Burn centered captions into exported clip (ON)"
                : "Burn centered captions into exported clip (OFF)"
            }
            className={`inline-flex h-9 items-center gap-2 rounded-full border px-3 text-xs font-medium transition-colors ${
              burnCaptions
                ? "border-cyan-400/45 bg-cyan-400/15 text-cyan-100"
                : "border-white/[0.1] bg-black/35 text-zinc-300 hover:border-white/25 hover:text-[#F5F5FA]"
            }`}
          >
            <Subtitles
              className={`h-3.5 w-3.5 ${burnCaptions ? "text-cyan-300" : "text-zinc-400"}`}
            />
            <span>Caption</span>
            <span
              className={`relative inline-flex h-4 w-7 items-center rounded-full transition-colors ${
                burnCaptions ? "bg-cyan-400" : "bg-white/20"
              }`}
            >
              <span
                className={`inline-block h-3 w-3 transform rounded-full bg-[#07070B] transition-transform ${
                  burnCaptions ? "translate-x-3.5" : "translate-x-0.5"
                }`}
              />
            </span>
          </button>

          {showYouTubeButton && (
            <button
              type="button"
              onClick={() => onOpenYouTube(startSec)}
              title={`Watch on YouTube at ${formatSeconds(startSec)}`}
              className="inline-flex h-9 items-center gap-1.5 rounded-full border border-white/[0.12] bg-white/[0.05] px-3.5 text-xs font-medium text-zinc-200 transition-colors hover:border-white/25 hover:text-[#F5F5FA]"
            >
              <ExternalLink className="h-3.5 w-3.5 text-rose-300" />
              <span>Watch on YouTube</span>
            </button>
          )}

          <button
            type="button"
            disabled={isProcessing || isExportingThis}
            onClick={() =>
              onExportClip(
                clip,
                startSec,
                endSec,
                edit.aspectRatio,
                edit.webcamPosition ?? "bottom_left",
                edit.webcamCrop,
                burnCaptions
              )
            }
            className="inline-flex h-9 items-center gap-2 rounded-full studio-accent-pill px-5 text-xs font-semibold text-white shadow-[0_0_20px_-6px_rgba(236,72,153,0.7)] transition-transform hover:scale-[1.02] disabled:opacity-45 disabled:pointer-events-none"
          >
            {isExportingThis ? (
              <>
                <Loader2 className="h-4 w-4 animate-spin" />
                <span>Exporting...</span>
              </>
            ) : (
              <>
                <Clapperboard className="h-4 w-4" />
                <span>Clip It</span>
              </>
            )}
          </button>
        </div>
      </div>
    </div>
  );
}
