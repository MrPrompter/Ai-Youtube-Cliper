import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { createPortal } from "react-dom";
import { invoke } from "@tauri-apps/api/core";
import {
  Bold,
  Clapperboard,
  Eye,
  EyeOff,
  Loader2,
  Pause,
  Play,
  Plus,
  RotateCcw,
  Scissors,
  Sliders,
  Subtitles,
  Trash2,
  X,
} from "lucide-react";
import {
  formatDurationDetailed,
  formatSeconds,
  type CaptionStyleConfig,
  type ClipAspectRatio,
  type ClipCandidate,
  type ClipFramePreview,
  type CustomCaptionCue,
  type LanguageMode,
  type Segment,
  type WebcamCropRect,
  type WebcamPosition,
} from "../types";
import {
  chunkTimedWordsToCues,
  clampCueTiming,
  computeSafeMargins,
  computeVerticalAlignment,
  createDefaultCaptionStyle,
  defaultWordsPerCueForAspect,
  extractClipTimedWords,
  getExportResolution,
  getFontSizeBounds,
  roundTenths,
  splitCaptionCue,
  wrapAndFitCaptionCue,
} from "../utils/captionLayout";

export interface CaptionModalPending {
  clip: ClipCandidate;
  startSec: number;
  endSec: number;
  aspectRatio: ClipAspectRatio;
  webcamPosition: WebcamPosition;
  webcamCrop?: WebcamCropRect;
  preloadedFrame?: ClipFramePreview | null;
}

interface CaptionPreviewModalProps {
  pending: CaptionModalPending | null;
  segments: Segment[];
  selectedLanguage: LanguageMode;
  audioStreamUrl: string | null;
  onCancel: () => void;
  onExportWithoutCaptions: (pending: CaptionModalPending) => void;
  onExportWithCaptions: (
    pending: CaptionModalPending,
    customCaptions: CustomCaptionCue[],
    captionStyle: CaptionStyleConfig
  ) => void;
}

const COLOR_SWATCHES = ["#FFFFFF", "#FACC15", "#22D3EE", "#F472B6", "#4ADE80", "#000000"];

function hexToRgba(hex: string, opacity: number): string {
  const clean = hex.replace("#", "").trim();
  if (clean.length === 6) {
    const r = parseInt(clean.slice(0, 2), 16);
    const g = parseInt(clean.slice(2, 4), 16);
    const b = parseInt(clean.slice(4, 6), 16);
    if (Number.isFinite(r) && Number.isFinite(g) && Number.isFinite(b)) {
      return `rgba(${r}, ${g}, ${b}, ${opacity.toFixed(2)})`;
    }
  }
  return `rgba(0, 0, 0, ${opacity.toFixed(2)})`;
}

function buildOutlineTextShadow(
  outlineWidthPx: number,
  outlineColor: string,
  shadowPx: number
): string {
  const shadows: string[] = [];
  if (outlineWidthPx > 0.2) {
    const w = outlineWidthPx;
    const d = w * 0.72;
    const offsets: [number, number][] = [
      [-w, 0],
      [w, 0],
      [0, -w],
      [0, w],
      [-d, -d],
      [d, -d],
      [-d, d],
      [d, d],
    ];
    for (const [ox, oy] of offsets) {
      shadows.push(`${ox.toFixed(2)}px ${oy.toFixed(2)}px 0 ${outlineColor}`);
    }
  }
  if (shadowPx > 0.2) {
    shadows.push(
      `${shadowPx.toFixed(2)}px ${shadowPx.toFixed(2)}px ${(shadowPx * 0.8).toFixed(2)}px rgba(0, 0, 0, 0.85)`
    );
  }
  return shadows.join(", ");
}

export function CaptionPreviewModal({
  pending,
  segments,
  selectedLanguage,
  audioStreamUrl,
  onCancel,
  onExportWithoutCaptions,
  onExportWithCaptions,
}: CaptionPreviewModalProps) {
  const open = pending !== null;
  const startSec = pending?.startSec ?? 0;
  const endSec = pending?.endSec ?? 1;
  const clipDuration = Math.max(0.5, roundTenths(endSec - startSec));
  const aspectRatio = pending?.aspectRatio ?? "9:16";

  const [frame, setFrame] = useState<ClipFramePreview | null>(null);
  const [frameLoading, setFrameLoading] = useState(false);
  const [frameError, setFrameError] = useState<string | null>(null);

  const [playhead, setPlayhead] = useState(0);
  const [isPlaying, setIsPlaying] = useState(false);
  const [showSafeArea, setShowSafeArea] = useState(true);

  const [wordsPerCue, setWordsPerCue] = useState(() =>
    defaultWordsPerCueForAspect(aspectRatio)
  );
  const [cues, setCues] = useState<CustomCaptionCue[]>([]);
  const [style, setStyle] = useState<CaptionStyleConfig>(() =>
    createDefaultCaptionStyle(aspectRatio, 1920)
  );

  const stageRef = useRef<HTMLDivElement | null>(null);
  const [stageSize, setStageSize] = useState<{ width: number; height: number }>({
    width: 300,
    height: 533,
  });
  const camCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const modalAudioRef = useRef<HTMLAudioElement | null>(null);
  const cueRowRefs = useRef<Map<string, HTMLDivElement>>(new Map());
  const rafRef = useRef<number | null>(null);
  const lastTickRef = useRef<number>(0);
  const playheadRef = useRef<number>(0);
  const lastScrolledCueIdRef = useRef<string | null>(null);
  const frameRequestSeqRef = useRef<number>(0);

  useEffect(() => {
    playheadRef.current = playhead;
  }, [playhead]);

  const resolution = useMemo(
    () => getExportResolution(aspectRatio, frame?.width, frame?.height),
    [aspectRatio, frame?.width, frame?.height]
  );

  const fontBounds = useMemo(
    () => getFontSizeBounds(aspectRatio, resolution.height),
    [aspectRatio, resolution.height]
  );

  const timedWords = useMemo(() => {
    if (!pending) return [];
    return extractClipTimedWords(segments, pending.startSec, pending.endSec, selectedLanguage);
  }, [pending, segments, selectedLanguage]);

  // Initialize modal state whenever a new clip is opened
  useEffect(() => {
    if (!pending) {
      setIsPlaying(false);
      setPlayhead(0);
      return;
    }

    const defaultWords = defaultWordsPerCueForAspect(pending.aspectRatio);
    const res = getExportResolution(
      pending.aspectRatio,
      pending.preloadedFrame?.width,
      pending.preloadedFrame?.height
    );
    const dur = Math.max(0.5, roundTenths(pending.endSec - pending.startSec));
    const words = extractClipTimedWords(
      segments,
      pending.startSec,
      pending.endSec,
      selectedLanguage
    );

    setWordsPerCue(defaultWords);
    setCues(chunkTimedWordsToCues(words, dur, defaultWords));
    setStyle(createDefaultCaptionStyle(pending.aspectRatio, res.height));
    setPlayhead(0);
    setIsPlaying(false);
    setShowSafeArea(true);
    setFrame(pending.preloadedFrame ?? null);
    setFrameError(null);
    lastScrolledCueIdRef.current = null;
  }, [pending, segments, selectedLanguage]);

  // Fetch initial frame if not preloaded
  const fetchFrameAt = useCallback(async (absSec: number) => {
    const seq = ++frameRequestSeqRef.current;
    setFrameLoading(true);
    setFrameError(null);
    try {
      const nextFrame = await invoke<ClipFramePreview>("extract_clip_frame", {
        startSec: absSec,
      });
      if (frameRequestSeqRef.current === seq) {
        setFrame(nextFrame);
      }
    } catch (err) {
      if (frameRequestSeqRef.current === seq) {
        setFrameError(String(err));
      }
    } finally {
      if (frameRequestSeqRef.current === seq) {
        setFrameLoading(false);
      }
    }
  }, []);

  useEffect(() => {
    if (!pending) return;
    if (pending.preloadedFrame) return;
    void fetchFrameAt(pending.startSec);
  }, [pending, fetchFrameAt]);

  // Measure preview stage dimensions for exact proportional font/margin scaling
  useEffect(() => {
    const el = stageRef.current;
    if (!el || !open) return;
    const updateSize = () => {
      const rect = el.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        setStageSize({ width: rect.width, height: rect.height });
      }
    };
    updateSize();
    const ro = new ResizeObserver(updateSize);
    ro.observe(el);
    return () => ro.disconnect();
  }, [open, aspectRatio]);

  // Draw 9:16+cam split frame on canvas when needed
  useEffect(() => {
    if (!open || aspectRatio !== "9:16+cam" || !frame?.data_url) return;
    const canvas = camCanvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const img = new Image();
    img.onload = () => {
      const cw = canvas.width;
      const ch = canvas.height;
      const crop = pending?.webcamCrop ?? {
        x: 0.02,
        y: 0.62,
        w: 0.28,
        h: 0.34,
        cam_out_h: 840,
      };
      const camOutH = Math.min(1120, Math.max(240, Math.round((crop.cam_out_h ?? 840) / 2) * 2));
      const gameOutH = Math.max(1, 1920 - camOutH);
      const previewCamH = Math.round((cw * camOutH) / 1080);
      const previewGameH = ch - previewCamH;

      ctx.clearRect(0, 0, cw, ch);

      const rawSx = crop.x * img.naturalWidth;
      const rawSy = crop.y * img.naturalHeight;
      const rawSw = Math.max(2, crop.w * img.naturalWidth);
      const rawSh = Math.max(2, crop.h * img.naturalHeight);
      const camTargetAr = 1080 / camOutH;
      const camDrawW = Math.min(rawSw, rawSh * camTargetAr);
      const camDrawH = Math.min(rawSh, rawSw / camTargetAr);
      const camDrawX = rawSx + (rawSw - camDrawW) / 2;
      const camDrawY = rawSy + (rawSh - camDrawH) / 2;
      ctx.drawImage(img, camDrawX, camDrawY, camDrawW, camDrawH, 0, 0, cw, previewCamH);

      const gameTargetAr = 1080 / gameOutH;
      const gameDrawW = Math.min(img.naturalWidth, img.naturalHeight * gameTargetAr);
      const gameDrawH = Math.min(img.naturalHeight, img.naturalWidth / gameTargetAr);
      const gx = (img.naturalWidth - gameDrawW) / 2;
      const gy = (img.naturalHeight - gameDrawH) / 2;
      ctx.drawImage(
        img,
        gx,
        gy,
        gameDrawW,
        gameDrawH,
        0,
        previewCamH,
        cw,
        previewGameH
      );

      ctx.fillStyle = "rgba(255,255,255,0.22)";
      ctx.fillRect(0, previewCamH - 1, cw, 1);
    };
    img.src = frame.data_url;
  }, [open, aspectRatio, frame, pending?.webcamCrop]);

  // Escape to close
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onCancel();
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open, onCancel]);

  // Playback loop (synced to modalAudioRef if audioStreamUrl is present, otherwise RAF timer)
  useEffect(() => {
    if (!open || !isPlaying) {
      if (rafRef.current !== null) {
        cancelAnimationFrame(rafRef.current);
        rafRef.current = null;
      }
      const audioEl = modalAudioRef.current;
      if (audioEl && !audioEl.paused) {
        audioEl.pause();
      }
      return;
    }

    const audioEl = modalAudioRef.current;
    if (audioEl && audioStreamUrl) {
      const targetAbs = Math.min(endSec, Math.max(startSec, startSec + playheadRef.current));
      if (Math.abs(audioEl.currentTime - targetAbs) > 0.15) {
        try {
          audioEl.currentTime = targetAbs;
        } catch {
          // ignore if metadata not loaded yet
        }
      }
      void audioEl.play().catch(() => {});
    }

    lastTickRef.current = performance.now();
    const tick = (now: number) => {
      const audio = modalAudioRef.current;
      let nextRel: number;
      if (audio && audioStreamUrl && !audio.paused && audio.readyState >= 2) {
        nextRel = Math.max(0, audio.currentTime - startSec);
      } else {
        const dt = Math.min(0.2, Math.max(0, (now - lastTickRef.current) / 1000));
        nextRel = playheadRef.current + dt;
      }
      lastTickRef.current = now;

      if (nextRel >= clipDuration) {
        setPlayhead(clipDuration);
        setIsPlaying(false);
        return;
      }
      setPlayhead(nextRel);
      rafRef.current = requestAnimationFrame(tick);
    };

    rafRef.current = requestAnimationFrame(tick);
    return () => {
      if (rafRef.current !== null) {
        cancelAnimationFrame(rafRef.current);
        rafRef.current = null;
      }
    };
  }, [open, isPlaying, audioStreamUrl, startSec, endSec, clipDuration]);

  const jumpToPlayhead = useCallback(
    (nextRel: number) => {
      const clamped = Math.min(clipDuration, Math.max(0, nextRel));
      setPlayhead(clamped);
      const audioEl = modalAudioRef.current;
      if (audioEl && audioStreamUrl && audioEl.readyState >= 1) {
        try {
          audioEl.currentTime = startSec + clamped;
        } catch {
          // ignore
        }
      }
    },
    [clipDuration, audioStreamUrl, startSec]
  );

  const togglePlayback = useCallback(() => {
    if (isPlaying) {
      setIsPlaying(false);
      return;
    }
    if (playhead >= clipDuration - 0.05) {
      jumpToPlayhead(0);
    }
    setIsPlaying(true);
  }, [isPlaying, playhead, clipDuration, jumpToPlayhead]);

  // Active cue lookup
  const activeCue = useMemo(() => {
    return (
      cues.find((c) => playhead >= c.start && playhead <= c.end && c.text.trim().length > 0) ??
      null
    );
  }, [cues, playhead]);

  // Scroll active cue gently into view during playback
  useEffect(() => {
    if (!isPlaying || !activeCue) return;
    if (lastScrolledCueIdRef.current === activeCue.id) return;
    lastScrolledCueIdRef.current = activeCue.id;
    const el = cueRowRefs.current.get(activeCue.id);
    if (el) {
      el.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }
  }, [isPlaying, activeCue]);

  const handleRechunkSlider = (nextWordsPerCue: number) => {
    const clamped = Math.min(6, Math.max(2, Math.round(nextWordsPerCue)));
    setWordsPerCue(clamped);
    if (timedWords.length > 0) {
      setCues(chunkTimedWordsToCues(timedWords, clipDuration, clamped));
    }
  };

  const handleResetToAuto = () => {
    const defWords = defaultWordsPerCueForAspect(aspectRatio);
    setWordsPerCue(defWords);
    setCues(chunkTimedWordsToCues(timedWords, clipDuration, defWords));
    setStyle(createDefaultCaptionStyle(aspectRatio, resolution.height));
  };

  const handleUpdateCue = (id: string, patch: Partial<CustomCaptionCue>) => {
    setCues((prev) =>
      prev.map((c) => {
        if (c.id !== id) return c;
        const merged = { ...c, ...patch };
        return patch.start !== undefined || patch.end !== undefined
          ? clampCueTiming(merged, clipDuration)
          : merged;
      })
    );
  };

  const handleSplitCue = (id: string) => {
    setCues((prev) => {
      const idx = prev.findIndex((c) => c.id === id);
      if (idx < 0) return prev;
      const target = prev[idx];
      if (target.end - target.start < 0.2) return prev;
      const [a, b] = splitCaptionCue(target, clipDuration);
      const next = [...prev];
      next.splice(idx, 1, a, b);
      return next;
    });
  };

  const handleDeleteCue = (id: string) => {
    setCues((prev) => prev.filter((c) => c.id !== id));
  };

  const handleAddCue = () => {
    setCues((prev) => {
      const sorted = [...prev].sort((a, b) => a.start - b.start);
      let insertStart = roundTenths(playhead);
      if (sorted.length > 0 && playhead === 0) {
        insertStart = roundTenths(Math.min(clipDuration - 0.5, sorted[sorted.length - 1].end));
      }
      insertStart = Math.max(0, Math.min(roundTenths(clipDuration - 0.2), insertStart));
      const insertEnd = roundTenths(Math.min(clipDuration, insertStart + 2.0));
      const newCue: CustomCaptionCue = clampCueTiming(
        {
          id: `cue-manual-${Date.now().toString(36)}`,
          start: insertStart,
          end: Math.max(roundTenths(insertStart + 0.5), insertEnd),
          text: "New caption",
        },
        clipDuration
      );
      return [...prev, newCue].sort((a, b) => a.start - b.start);
    });
  };

  // Layout math for live preview caption & safe area border
  const scale = stageSize.width / Math.max(1, resolution.width);
  const margins = useMemo(
    () => computeSafeMargins(resolution.width, resolution.height),
    [resolution.width, resolution.height]
  );

  const fittedActiveCue = useMemo(() => {
    if (!activeCue) return null;
    return wrapAndFitCaptionCue(activeCue.text, style, resolution.width, resolution.height);
  }, [activeCue, style, resolution.width, resolution.height]);

  const verticalAlign = useMemo(
    () => computeVerticalAlignment(style.verticalPosition, resolution.height, margins.minMarginV),
    [style.verticalPosition, resolution.height, margins.minMarginV]
  );

  if (!pending || typeof document === "undefined") return null;

  const previewStageContainerStyle: CSSProperties =
    aspectRatio === "9:16" || aspectRatio === "9:16+cam"
      ? { aspectRatio: "9 / 16", height: "min(56vh, 520px)", maxWidth: "100%" }
      : aspectRatio === "1:1"
        ? { aspectRatio: "1 / 1", height: "min(50vh, 430px)", maxWidth: "100%" }
        : { aspectRatio: `${resolution.width} / ${resolution.height}`, width: "100%", maxHeight: "46vh" };

  const safeAreaStyle: CSSProperties = {
    left: `${(margins.marginL / resolution.width) * 100}%`,
    right: `${(margins.marginR / resolution.width) * 100}%`,
    top: `${(margins.minMarginV / resolution.height) * 100}%`,
    bottom: `${(margins.minMarginV / resolution.height) * 100}%`,
  };

  const renderCaptionOverlay = () => {
    if (!fittedActiveCue || fittedActiveCue.lines.length === 0) return null;

    const scaledFs = Math.max(8, fittedActiveCue.effectiveFontSize * scale);
    const scaledOutline = style.outlineWidth * scale;
    const scaledShadow = style.shadow * scale;
    const marginLPct = (margins.marginL / resolution.width) * 100;
    const marginRPct = (margins.marginR / resolution.width) * 100;

    const verticalPosStyle: CSSProperties =
      verticalAlign.mode === "center"
        ? { top: "50%", transform: "translateY(-50%)" }
        : verticalAlign.mode === "top"
          ? { top: `${(verticalAlign.marginVPx / resolution.height) * 100}%` }
          : { bottom: `${(verticalAlign.marginVPx / resolution.height) * 100}%` };

    const textStyle: CSSProperties = {
      fontFamily: fittedActiveCue.hasDevanagari
        ? '"Nirmala UI", "Inter", sans-serif'
        : '"Inter", sans-serif',
      fontSize: `${scaledFs.toFixed(2)}px`,
      fontWeight: style.bold ? 700 : 400,
      lineHeight: 1.24,
      color: style.textColor,
      textShadow: style.backgroundBox
        ? scaledShadow > 0.2
          ? `${scaledShadow.toFixed(2)}px ${scaledShadow.toFixed(2)}px ${(scaledShadow * 0.8).toFixed(2)}px rgba(0,0,0,0.85)`
          : undefined
        : buildOutlineTextShadow(scaledOutline, style.outlineColor, scaledShadow),
      backgroundColor: style.backgroundBox
        ? hexToRgba(style.backgroundColor, style.backgroundOpacity)
        : undefined,
      padding: style.backgroundBox
        ? `${Math.max(2, scaledFs * 0.14).toFixed(1)}px ${Math.max(5, scaledFs * 0.28).toFixed(1)}px`
        : undefined,
      borderRadius: style.backgroundBox ? `${Math.max(3, scaledFs * 0.16).toFixed(1)}px` : undefined,
      display: "inline-block",
      maxWidth: "100%",
      wordBreak: "break-word",
    };

    return (
      <div
        style={{
          position: "absolute",
          left: `${marginLPct}%`,
          right: `${marginRPct}%`,
          ...verticalPosStyle,
          pointerEvents: "none",
          textAlign: "center",
          zIndex: 20,
        }}
      >
        <div style={textStyle}>
          {fittedActiveCue.lines.map((line, i) => (
            <div key={i}>{line}</div>
          ))}
        </div>
      </div>
    );
  };

  const modalNode = (
    <div
      data-caption-modal="true"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-4 backdrop-blur-md"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) {
          onCancel();
        }
      }}
    >
      {audioStreamUrl && (
        <audio
          ref={modalAudioRef}
          src={audioStreamUrl}
          preload="metadata"
          onEnded={() => setIsPlaying(false)}
        />
      )}

      <div className="flex max-h-[92vh] w-full max-w-[1220px] flex-col overflow-hidden rounded-3xl glass-capsule shadow-omnibar">
        {/* Header */}
        <div className="flex items-center justify-between gap-3 border-b border-white/[0.08] px-6 py-4">
          <div className="min-w-0 flex items-center gap-3">
            <span className="inline-flex items-center gap-1.5 rounded-full border border-cyan-400/40 bg-cyan-400/15 px-3 py-1 font-mono text-[11px] font-semibold text-cyan-200">
              <Subtitles className="h-3.5 w-3.5" />
              <span>Caption Studio</span>
            </span>
            <span className="rounded-full border border-white/[0.1] bg-white/[0.05] px-2.5 py-0.5 font-mono text-[11px] text-zinc-200">
              {aspectRatio === "9:16+cam" ? "9:16 with Cam" : aspectRatio} • {resolution.width}×{resolution.height}
            </span>
            <h2 className="truncate text-sm font-semibold text-[#F5F5FA]">
              {pending.clip.title}
            </h2>
          </div>

          <button
            type="button"
            onClick={onCancel}
            aria-label="Close caption preview modal"
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full border border-white/[0.1] bg-white/[0.05] text-zinc-300 transition-colors hover:bg-white/[0.14] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Two-Pane Body */}
        <div className="grid min-h-0 flex-1 grid-cols-1 gap-5 overflow-hidden p-5 lg:grid-cols-[440px_1fr]">
          {/* Left Pane: Ratio-Matched Live Preview */}
          <div className="flex flex-col justify-between gap-3 overflow-y-auto rounded-2xl border border-white/[0.08] bg-black/40 p-4">
            <div className="flex items-center justify-between gap-2">
              <span className="font-mono text-[11px] font-semibold uppercase tracking-wider text-zinc-300">
                Live Ratio Preview
              </span>
              <div className="flex items-center gap-2">
                {frame && (
                  <button
                    type="button"
                    disabled={frameLoading}
                    onClick={() => void fetchFrameAt(startSec + playhead)}
                    title="Capture video frame at current playhead"
                    className="inline-flex items-center gap-1 rounded-full border border-white/[0.1] bg-white/[0.05] px-2.5 py-1 text-[11px] font-medium text-zinc-300 hover:border-white/25 hover:text-white disabled:opacity-50"
                  >
                    {frameLoading ? (
                      <Loader2 className="h-3 w-3 animate-spin" />
                    ) : (
                      <RotateCcw className="h-3 w-3" />
                    )}
                    <span>Sync Frame</span>
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => setShowSafeArea((v) => !v)}
                  className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                    showSafeArea
                      ? "border-cyan-400/40 bg-cyan-400/15 text-cyan-200"
                      : "border-white/[0.1] bg-white/[0.05] text-zinc-300 hover:text-white"
                  }`}
                >
                  {showSafeArea ? <Eye className="h-3 w-3" /> : <EyeOff className="h-3 w-3" />}
                  <span>Safe Area</span>
                </button>
              </div>
            </div>

            {/* Ratio Frame Stage */}
            <div className="flex flex-1 items-center justify-center py-1">
              <div
                ref={stageRef}
                style={previewStageContainerStyle}
                className="relative overflow-hidden rounded-xl border border-white/[0.16] bg-[#07070B] shadow-2xl"
              >
                {aspectRatio === "9:16+cam" && frame ? (
                  <canvas
                    ref={camCanvasRef}
                    width={360}
                    height={640}
                    className="h-full w-full object-contain"
                  />
                ) : frame ? (
                  <img
                    src={frame.data_url}
                    alt="Clip preview frame"
                    className="h-full w-full object-cover select-none"
                    draggable={false}
                  />
                ) : (
                  <div className="flex h-full w-full flex-col items-center justify-center gap-2 bg-[#07070B] px-4 text-center">
                    {frameLoading ? (
                      <>
                        <Loader2 className="h-6 w-6 animate-spin text-cyan-300" />
                        <span className="text-[11px] text-zinc-400">Loading preview frame...</span>
                      </>
                    ) : (
                      <>
                        <div className="h-12 w-3/4 rounded-full bg-gradient-to-r from-indigo-500/30 via-pink-500/30 to-cyan-500/30 blur-md" />
                        <span className="text-[11px] font-medium text-zinc-400">
                          {frameError ? "Audio / Timeline Preview" : "Audio Waveform Canvas"}
                        </span>
                      </>
                    )}
                  </div>
                )}

                {/* Safe Area Margin Border */}
                {showSafeArea && (
                  <div
                    style={safeAreaStyle}
                    className="pointer-events-none absolute z-10 rounded-lg border border-dashed border-cyan-300/60"
                  >
                    <span className="absolute left-1.5 top-1 rounded bg-black/70 px-1.5 py-0.5 font-mono text-[9px] font-semibold text-cyan-200">
                      SAFE AREA
                    </span>
                  </div>
                )}

                {/* Active Caption Cue Overlay */}
                {renderCaptionOverlay()}
              </div>
            </div>

            {/* Scrubber & Play/Pause Controls */}
            <div className="space-y-2 rounded-2xl border border-white/[0.08] bg-black/35 px-3.5 py-3">
              <div className="flex items-center justify-between gap-2 font-mono text-[11px]">
                <span className="font-semibold text-white tabular-nums">
                  {formatDurationDetailed(playhead)} / {formatDurationDetailed(clipDuration)}
                </span>
                <span className="text-zinc-400 tabular-nums">
                  Stream @ {formatSeconds(startSec + playhead)}
                </span>
              </div>

              <div className="flex items-center gap-3">
                <button
                  type="button"
                  onClick={togglePlayback}
                  aria-label={isPlaying ? "Pause preview" : "Play preview"}
                  className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-white text-[#0A0A0F] transition-colors hover:bg-zinc-200"
                >
                  {isPlaying ? (
                    <Pause className="h-4 w-4 fill-current" />
                  ) : (
                    <Play className="h-4 w-4 fill-current ml-0.5" />
                  )}
                </button>

                <input
                  type="range"
                  min={0}
                  max={clipDuration}
                  step={0.05}
                  value={Math.min(clipDuration, Math.max(0, playhead))}
                  onChange={(e) => {
                    setIsPlaying(false);
                    jumpToPlayhead(parseFloat(e.target.value));
                  }}
                  aria-label="Caption preview scrubber"
                  style={{
                    background: `linear-gradient(to right, #22d3ee ${(playhead / Math.max(0.1, clipDuration)) * 100}%, rgba(255,255,255,0.2) ${(playhead / Math.max(0.1, clipDuration)) * 100}%)`,
                  }}
                  className="mono-slider-lg flex-1 rounded-full"
                />
              </div>
            </div>
          </div>

          {/* Right Pane: Per-Second Caption List & Style Controls */}
          <div className="flex min-h-0 flex-col gap-3 overflow-hidden">
            {/* Re-Chunk & Cue Toolbar */}
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-white/[0.08] bg-black/35 px-4 py-2.5">
              <div className="flex items-center gap-3">
                <span className="font-mono text-[11px] font-semibold text-zinc-300">
                  Re-chunk
                </span>
                <input
                  type="range"
                  min={2}
                  max={6}
                  step={1}
                  disabled={timedWords.length === 0}
                  value={wordsPerCue}
                  onChange={(e) => handleRechunkSlider(parseInt(e.target.value, 10))}
                  aria-label="Words per caption cue"
                  className="mono-slider w-24 disabled:opacity-40"
                />
                <span className="rounded-full border border-white/[0.1] bg-white/[0.06] px-2.5 py-0.5 font-mono text-[11px] font-semibold text-white">
                  {wordsPerCue} words
                </span>
              </div>

              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={handleAddCue}
                  className="inline-flex items-center gap-1 rounded-full border border-cyan-400/35 bg-cyan-400/15 px-3 py-1 text-xs font-semibold text-cyan-100 hover:bg-cyan-400/25"
                >
                  <Plus className="h-3.5 w-3.5" />
                  <span>Add Cue</span>
                </button>
                <button
                  type="button"
                  onClick={handleResetToAuto}
                  className="inline-flex items-center gap-1 rounded-full border border-white/[0.12] bg-white/[0.05] px-3 py-1 text-xs font-medium text-zinc-200 hover:bg-white/[0.12]"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  <span>Reset to Auto</span>
                </button>
              </div>
            </div>

            {/* Per-Second Caption Cues List */}
            <div className="min-h-[180px] flex-1 space-y-2 overflow-y-auto pr-1">
              {cues.length === 0 ? (
                <div className="flex h-full min-h-[140px] flex-col items-center justify-center rounded-2xl border border-dashed border-white/[0.12] bg-black/25 p-6 text-center">
                  <p className="text-xs font-medium text-zinc-300">
                    No caption cues in this clip range.
                  </p>
                  <button
                    type="button"
                    onClick={handleAddCue}
                    className="mt-3 inline-flex items-center gap-1.5 rounded-full border border-cyan-400/35 bg-cyan-400/15 px-3.5 py-1.5 text-xs font-semibold text-cyan-100 hover:bg-cyan-400/25"
                  >
                    <Plus className="h-3.5 w-3.5" />
                    <span>Add First Cue</span>
                  </button>
                </div>
              ) : (
                cues.map((cue, idx) => {
                  const isActive = activeCue?.id === cue.id;
                  return (
                    <div
                      key={cue.id}
                      ref={(node) => {
                        if (node) cueRowRefs.current.set(cue.id, node);
                        else cueRowRefs.current.delete(cue.id);
                      }}
                      onClick={() => {
                        setIsPlaying(false);
                        jumpToPlayhead(cue.start);
                      }}
                      className={`cursor-pointer rounded-2xl border p-3 transition-colors ${
                        isActive
                          ? "border-cyan-400/55 bg-cyan-400/[0.09]"
                          : "border-white/[0.08] bg-black/30 hover:border-white/20"
                      }`}
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-mono text-[11px] font-semibold text-zinc-400">
                            #{idx + 1}
                          </span>
                          <span className="rounded-full bg-white/[0.06] px-2 py-0.5 font-mono text-[10px] text-zinc-200 tabular-nums">
                            {formatDurationDetailed(cue.start)} – {formatDurationDetailed(cue.end)}
                          </span>

                          <div
                            className="flex items-center gap-1 font-mono text-[10px]"
                            onClick={(e) => e.stopPropagation()}
                          >
                            <label className="flex items-center gap-1 text-zinc-400">
                              <span>Start</span>
                              <input
                                type="number"
                                min={0}
                                max={Math.max(0, roundTenths(clipDuration - 0.1))}
                                step={0.1}
                                value={cue.start}
                                onChange={(e) =>
                                  handleUpdateCue(cue.id, {
                                    start: parseFloat(e.target.value) || 0,
                                  })
                                }
                                className="w-16 rounded-lg border border-white/[0.12] bg-black/50 px-1.5 py-0.5 text-[11px] text-white tabular-nums focus:border-cyan-400/60 focus:outline-none"
                              />
                            </label>
                            <label className="flex items-center gap-1 text-zinc-400">
                              <span>End</span>
                              <input
                                type="number"
                                min={0.1}
                                max={clipDuration}
                                step={0.1}
                                value={cue.end}
                                onChange={(e) =>
                                  handleUpdateCue(cue.id, {
                                    end: parseFloat(e.target.value) || 0.1,
                                  })
                                }
                                className="w-16 rounded-lg border border-white/[0.12] bg-black/50 px-1.5 py-0.5 text-[11px] text-white tabular-nums focus:border-cyan-400/60 focus:outline-none"
                              />
                            </label>
                          </div>
                        </div>

                        <div
                          className="flex items-center gap-1"
                          onClick={(e) => e.stopPropagation()}
                        >
                          <button
                            type="button"
                            disabled={cue.end - cue.start < 0.2}
                            onClick={() => handleSplitCue(cue.id)}
                            title="Split cue into two"
                            className="inline-flex h-6 items-center gap-1 rounded-full border border-white/[0.1] bg-white/[0.04] px-2 text-[10px] font-medium text-zinc-300 hover:border-white/25 hover:text-white disabled:opacity-40"
                          >
                            <Scissors className="h-2.5 w-2.5" />
                            <span>Split</span>
                          </button>
                          <button
                            type="button"
                            onClick={() => handleDeleteCue(cue.id)}
                            title="Delete cue"
                            className="flex h-6 w-6 items-center justify-center rounded-full border border-white/[0.1] bg-white/[0.04] text-zinc-400 hover:border-rose-400/50 hover:bg-rose-500/15 hover:text-rose-300"
                          >
                            <Trash2 className="h-3 w-3" />
                          </button>
                        </div>
                      </div>

                      <textarea
                        rows={2}
                        value={cue.text}
                        onClick={(e) => {
                          e.stopPropagation();
                          setIsPlaying(false);
                          jumpToPlayhead(cue.start);
                        }}
                        onChange={(e) => handleUpdateCue(cue.id, { text: e.target.value })}
                        placeholder="Caption text..."
                        className="mt-2 w-full resize-none rounded-xl border border-white/[0.09] bg-black/45 px-2.5 py-1.5 text-xs leading-snug text-[#F5F5FA] placeholder:text-zinc-500 focus:border-cyan-400/50 focus:outline-none"
                      />
                    </div>
                  );
                })
              )}
            </div>

            {/* Style Customization Controls */}
            <div className="space-y-2.5 rounded-2xl border border-white/[0.08] bg-black/35 p-3.5">
              <div className="flex items-center justify-between">
                <span className="inline-flex items-center gap-1.5 font-mono text-[11px] font-semibold uppercase tracking-wider text-zinc-300">
                  <Sliders className="h-3.5 w-3.5 text-cyan-300" />
                  <span>Caption Style</span>
                </span>
                <span className="font-mono text-[10px] text-zinc-400">
                  Font: Inter (Auto-clamped to Safe Area)
                </span>
              </div>

              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                {/* Font Size + Bold */}
                <div className="flex items-center gap-2 rounded-xl border border-white/[0.07] bg-black/30 px-2.5 py-1.5">
                  <span className="text-[11px] text-zinc-300">Size</span>
                  <input
                    type="range"
                    min={fontBounds.min}
                    max={fontBounds.max}
                    step={1}
                    value={Math.min(fontBounds.max, Math.max(fontBounds.min, style.fontSize))}
                    onChange={(e) =>
                      setStyle((s) => ({ ...s, fontSize: parseInt(e.target.value, 10) }))
                    }
                    className="mono-slider flex-1"
                  />
                  <span className="w-9 text-right font-mono text-[11px] text-white tabular-nums">
                    {style.fontSize}px
                  </span>
                  <button
                    type="button"
                    onClick={() => setStyle((s) => ({ ...s, bold: !s.bold }))}
                    title="Toggle Bold"
                    className={`flex h-6 w-6 items-center justify-center rounded-md border text-xs transition-colors ${
                      style.bold
                        ? "border-cyan-400/50 bg-cyan-400/20 text-cyan-100"
                        : "border-white/[0.1] bg-white/[0.04] text-zinc-400"
                    }`}
                  >
                    <Bold className="h-3.5 w-3.5" />
                  </button>
                </div>

                {/* Vertical Position */}
                <div className="flex items-center gap-2 rounded-xl border border-white/[0.07] bg-black/30 px-2.5 py-1.5">
                  <span className="text-[11px] text-zinc-300">Pos Y</span>
                  <input
                    type="range"
                    min={8}
                    max={92}
                    step={1}
                    value={style.verticalPosition}
                    onChange={(e) =>
                      setStyle((s) => ({
                        ...s,
                        verticalPosition: parseInt(e.target.value, 10),
                      }))
                    }
                    className="mono-slider flex-1"
                  />
                  <div className="flex items-center gap-1">
                    {[
                      { label: "Top", val: 14 },
                      { label: "Mid", val: 50 },
                      { label: "Bot", val: 84 },
                    ].map((preset) => (
                      <button
                        key={preset.label}
                        type="button"
                        onClick={() =>
                          setStyle((s) => ({ ...s, verticalPosition: preset.val }))
                        }
                        className={`rounded px-1.5 py-0.5 font-mono text-[10px] ${
                          Math.abs(style.verticalPosition - preset.val) < 3
                            ? "bg-white/20 text-white"
                            : "text-zinc-400 hover:text-white"
                        }`}
                      >
                        {preset.label}
                      </button>
                    ))}
                  </div>
                </div>

                {/* Text Color + Swatches */}
                <div className="flex items-center justify-between gap-2 rounded-xl border border-white/[0.07] bg-black/30 px-2.5 py-1.5">
                  <span className="text-[11px] text-zinc-300">Text</span>
                  <div className="flex items-center gap-1.5">
                    {COLOR_SWATCHES.slice(0, 5).map((col) => (
                      <button
                        key={col}
                        type="button"
                        onClick={() => setStyle((s) => ({ ...s, textColor: col }))}
                        style={{ backgroundColor: col }}
                        className={`h-4 w-4 rounded-full border ${
                          style.textColor.toUpperCase() === col
                            ? "border-cyan-300 ring-1 ring-cyan-300"
                            : "border-white/30"
                        }`}
                        aria-label={`Set text color ${col}`}
                      />
                    ))}
                    <input
                      type="color"
                      value={style.textColor}
                      onChange={(e) =>
                        setStyle((s) => ({ ...s, textColor: e.target.value.toUpperCase() }))
                      }
                      aria-label="Custom text color"
                      className="h-5 w-6 cursor-pointer rounded border border-white/20 bg-transparent p-0"
                    />
                  </div>
                </div>

                {/* Outline Color + Width */}
                <div className="flex items-center gap-2 rounded-xl border border-white/[0.07] bg-black/30 px-2.5 py-1.5">
                  <span className="text-[11px] text-zinc-300">Outline</span>
                  <input
                    type="color"
                    value={style.outlineColor}
                    onChange={(e) =>
                      setStyle((s) => ({ ...s, outlineColor: e.target.value.toUpperCase() }))
                    }
                    aria-label="Outline color"
                    className="h-5 w-6 shrink-0 cursor-pointer rounded border border-white/20 bg-transparent p-0"
                  />
                  <input
                    type="range"
                    min={0}
                    max={10}
                    step={0.5}
                    value={style.outlineWidth}
                    onChange={(e) =>
                      setStyle((s) => ({ ...s, outlineWidth: parseFloat(e.target.value) }))
                    }
                    className="mono-slider flex-1"
                  />
                  <span className="w-7 text-right font-mono text-[11px] text-white tabular-nums">
                    {style.outlineWidth}
                  </span>
                </div>

                {/* Shadow */}
                <div className="flex items-center gap-2 rounded-xl border border-white/[0.07] bg-black/30 px-2.5 py-1.5">
                  <span className="text-[11px] text-zinc-300">Shadow</span>
                  <input
                    type="range"
                    min={0}
                    max={8}
                    step={0.5}
                    value={style.shadow}
                    onChange={(e) =>
                      setStyle((s) => ({ ...s, shadow: parseFloat(e.target.value) }))
                    }
                    className="mono-slider flex-1"
                  />
                  <span className="w-7 text-right font-mono text-[11px] text-white tabular-nums">
                    {style.shadow}
                  </span>
                </div>

                {/* Background Box */}
                <div className="flex items-center gap-2 rounded-xl border border-white/[0.07] bg-black/30 px-2.5 py-1.5">
                  <label className="flex cursor-pointer items-center gap-1.5 text-[11px] text-zinc-300">
                    <input
                      type="checkbox"
                      checked={style.backgroundBox}
                      onChange={(e) =>
                        setStyle((s) => ({ ...s, backgroundBox: e.target.checked }))
                      }
                      className="accent-cyan-400"
                    />
                    <span>Box</span>
                  </label>
                  {style.backgroundBox && (
                    <>
                      <input
                        type="color"
                        value={style.backgroundColor}
                        onChange={(e) =>
                          setStyle((s) => ({
                            ...s,
                            backgroundColor: e.target.value.toUpperCase(),
                          }))
                        }
                        aria-label="Background box color"
                        className="h-5 w-6 shrink-0 cursor-pointer rounded border border-white/20 bg-transparent p-0"
                      />
                      <input
                        type="range"
                        min={0.15}
                        max={0.95}
                        step={0.05}
                        value={style.backgroundOpacity}
                        onChange={(e) =>
                          setStyle((s) => ({
                            ...s,
                            backgroundOpacity: parseFloat(e.target.value),
                          }))
                        }
                        className="mono-slider flex-1"
                      />
                      <span className="w-8 text-right font-mono text-[10px] text-zinc-200 tabular-nums">
                        {Math.round(style.backgroundOpacity * 100)}%
                      </span>
                    </>
                  )}
                </div>
              </div>
            </div>
          </div>
        </div>

        {/* Footer Actions */}
        <div className="flex flex-wrap items-center justify-between gap-3 border-t border-white/[0.08] px-6 py-3.5">
          <span className="text-xs text-zinc-400">
            {cues.filter((c) => c.text.trim().length > 0).length} cue(s) • Click any cue to jump playhead
          </span>

          <div className="flex flex-wrap items-center gap-2.5">
            <button
              type="button"
              onClick={onCancel}
              className="rounded-full border border-white/[0.12] bg-white/[0.05] px-4 py-2 text-xs font-medium text-zinc-200 transition-colors hover:bg-white/[0.1]"
            >
              Cancel
            </button>
            <button
              type="button"
              onClick={() => onExportWithoutCaptions(pending)}
              className="rounded-full border border-white/[0.14] bg-white/[0.08] px-4 py-2 text-xs font-semibold text-[#F5F5FA] transition-colors hover:bg-white/[0.16]"
            >
              Export Without Captions
            </button>
            <button
              type="button"
              onClick={() =>
                onExportWithCaptions(
                  pending,
                  cues
                    .filter((c) => c.text.trim().length > 0)
                    .map((c) => clampCueTiming(c, clipDuration)),
                  style
                )
              }
              className="inline-flex items-center gap-1.5 rounded-full studio-accent-pill px-5 py-2 text-xs font-semibold text-white shadow-[0_0_24px_-6px_rgba(236,72,153,0.75)] transition-transform hover:scale-[1.02]"
            >
              <Clapperboard className="h-3.5 w-3.5" />
              <span>Export Clip with Captions</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );

  return createPortal(modalNode, document.body);
}
