import { useCallback, useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { Clapperboard, Loader2, Move, RotateCcw, X } from "lucide-react";
import {
  formatSeconds,
  type ClipFramePreview,
  type WebcamCropRect,
} from "../types";

interface WebcamCropModalProps {
  open: boolean;
  clipTitle: string;
  startSec: number;
  loading: boolean;
  error: string | null;
  frame: ClipFramePreview | null;
  initialCrop?: WebcamCropRect;
  onCancel: () => void;
  onConfirm: (crop: WebcamCropRect) => void;
}

type ResizeHandle = "nw" | "ne" | "sw" | "se" | "n" | "s" | "w" | "e";

type DragMode =
  | { kind: "move"; startClientX: number; startClientY: number; orig: WebcamCropRect }
  | {
      kind: "resize";
      handle: ResizeHandle;
      orig: WebcamCropRect;
    };

const MIN_NORM = 0.06;
const MIN_CAM_OUT_H = 240;
const MAX_CAM_OUT_H = 1120;

function roundEvenClamped(val: number, min: number, max: number): number {
  const clamped = Math.max(min, Math.min(max, val));
  return Math.max(min, Math.min(max, Math.round(clamped / 2) * 2));
}

function computeNaturalCamOutH(crop: WebcamCropRect, imgW: number, imgH: number): number {
  const pxW = Math.max(1, crop.w * imgW);
  const pxH = Math.max(1, crop.h * imgH);
  return roundEvenClamped((1080 * pxH) / pxW, MIN_CAM_OUT_H, MAX_CAM_OUT_H);
}

function buildDefaultCrop(imgW: number, imgH: number): WebcamCropRect {
  const aspect = imgW / Math.max(1, imgH);
  let w = 0.28;
  let h = (w * aspect) / (16 / 9);
  if (h < 0.24) h = 0.28;
  if (h > 0.45) h = 0.45;
  w = Math.min(0.95, Math.max(MIN_NORM, w));
  h = Math.min(0.95, Math.max(MIN_NORM, h));
  return {
    x: 0.02,
    y: Math.max(0, 0.96 - h),
    w,
    h,
  };
}

function clampFreeformCrop(candidate: WebcamCropRect): WebcamCropRect {
  const w = Math.min(1, Math.max(MIN_NORM, candidate.w));
  const h = Math.min(1, Math.max(MIN_NORM, candidate.h));
  const x = Math.min(Math.max(0, candidate.x), Math.max(0, 1 - w));
  const y = Math.min(Math.max(0, candidate.y), Math.max(0, 1 - h));
  return { x, y, w, h };
}

export function WebcamCropModal({
  open,
  clipTitle,
  startSec,
  loading,
  error,
  frame,
  initialCrop,
  onCancel,
  onConfirm,
}: WebcamCropModalProps) {
  const imgW = frame?.width || 1920;
  const imgH = frame?.height || 1080;

  const [crop, setCrop] = useState<WebcamCropRect>(() =>
    initialCrop ? clampFreeformCrop(initialCrop) : buildDefaultCrop(imgW, imgH)
  );
  const [camOutH, setCamOutH] = useState<number>(() =>
    initialCrop?.cam_out_h
      ? roundEvenClamped(initialCrop.cam_out_h, MIN_CAM_OUT_H, MAX_CAM_OUT_H)
      : computeNaturalCamOutH(
          initialCrop ? clampFreeformCrop(initialCrop) : buildDefaultCrop(imgW, imgH),
          imgW,
          imgH
        )
  );

  const stageRef = useRef<HTMLDivElement | null>(null);
  const previewCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const loadedImageRef = useRef<HTMLImageElement | null>(null);
  const dragRef = useRef<DragMode | null>(null);

  useEffect(() => {
    if (!open || !frame) return;
    const nextCrop = initialCrop
      ? clampFreeformCrop(initialCrop)
      : buildDefaultCrop(frame.width, frame.height);
    setCrop(nextCrop);
    setCamOutH(
      initialCrop?.cam_out_h
        ? roundEvenClamped(initialCrop.cam_out_h, MIN_CAM_OUT_H, MAX_CAM_OUT_H)
        : computeNaturalCamOutH(nextCrop, frame.width, frame.height)
    );
  }, [open, frame, initialCrop]);

  // Draw live 9:16 split preview matching exact GPU center-crop math (zero stretching)
  const redrawPreview = useCallback(() => {
    const canvas = previewCanvasRef.current;
    const img = loadedImageRef.current;
    if (!canvas || !img || !img.complete || img.naturalWidth === 0) return;

    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const cw = canvas.width;
    const ch = canvas.height; // 180x320 (exact 9:16)
    const previewCamH = Math.round((cw * camOutH) / 1080);
    const previewGameH = ch - previewCamH;
    const gameOutH = 1920 - camOutH;

    ctx.clearRect(0, 0, cw, ch);

    // Top slot: center-crop user's free-form webcam selection to match 1080 : camOutH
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

    // Bottom slot: center-crop gameplay to match 1080 : gameOutH
    const gameTargetAr = 1080 / Math.max(1, gameOutH);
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

    // Subtle divider line between cam and gameplay
    ctx.fillStyle = "rgba(255,255,255,0.24)";
    ctx.fillRect(0, previewCamH - 1, cw, 1);
  }, [crop, camOutH]);

  useEffect(() => {
    if (!frame?.data_url) {
      loadedImageRef.current = null;
      return;
    }
    const img = new Image();
    img.onload = () => {
      loadedImageRef.current = img;
      redrawPreview();
    };
    img.src = frame.data_url;
  }, [frame?.data_url, redrawPreview]);

  useEffect(() => {
    redrawPreview();
  }, [redrawPreview]);

  useEffect(() => {
    if (!open) return;
    const handlePointerMove = (e: PointerEvent) => {
      const drag = dragRef.current;
      const stage = stageRef.current;
      if (!drag || !stage) return;

      const rect = stage.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;

      if (drag.kind === "move") {
        const dx = (e.clientX - drag.startClientX) / rect.width;
        const dy = (e.clientY - drag.startClientY) / rect.height;
        setCrop({
          x: Math.min(Math.max(0, drag.orig.x + dx), 1 - drag.orig.w),
          y: Math.min(Math.max(0, drag.orig.y + dy), 1 - drag.orig.h),
          w: drag.orig.w,
          h: drag.orig.h,
        });
      } else {
        const px = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
        const py = Math.min(1, Math.max(0, (e.clientY - rect.top) / rect.height));
        let left = drag.orig.x;
        let right = drag.orig.x + drag.orig.w;
        let top = drag.orig.y;
        let bottom = drag.orig.y + drag.orig.h;

        const h = drag.handle;
        if (h === "w" || h === "nw" || h === "sw") {
          left = Math.min(px, right - MIN_NORM);
        }
        if (h === "e" || h === "ne" || h === "se") {
          right = Math.max(px, left + MIN_NORM);
        }
        if (h === "n" || h === "nw" || h === "ne") {
          top = Math.min(py, bottom - MIN_NORM);
        }
        if (h === "s" || h === "sw" || h === "se") {
          bottom = Math.max(py, top + MIN_NORM);
        }

        const nextCrop = clampFreeformCrop({
          x: left,
          y: top,
          w: right - left,
          h: bottom - top,
        });
        setCrop(nextCrop);
        setCamOutH(computeNaturalCamOutH(nextCrop, imgW, imgH));
      }
    };

    const handlePointerUp = () => {
      dragRef.current = null;
    };

    window.addEventListener("pointermove", handlePointerMove);
    window.addEventListener("pointerup", handlePointerUp);
    return () => {
      window.removeEventListener("pointermove", handlePointerMove);
      window.removeEventListener("pointerup", handlePointerUp);
    };
  }, [open, imgW, imgH]);

  const startMove = (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    dragRef.current = {
      kind: "move",
      startClientX: e.clientX,
      startClientY: e.clientY,
      orig: crop,
    };
  };

  const startResize = (handle: ResizeHandle) => (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    dragRef.current = {
      kind: "resize",
      handle,
      orig: crop,
    };
  };

  const cropPxW = Math.round(crop.w * imgW);
  const cropPxH = Math.round(crop.h * imgH);
  const gameOutH = 1920 - camOutH;

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-4"
        >
          <motion.div
            initial={{ opacity: 0, scale: 0.96, y: 12 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 12 }}
            transition={{ duration: 0.18 }}
            className="w-full max-w-5xl rounded-3xl glass-capsule p-5 shadow-omnibar"
          >
            {/* Header */}
            <div className="flex items-start justify-between gap-3 border-b border-white/[0.08] pb-3.5">
              <div className="min-w-0">
                <div className="flex items-center gap-2">
                  <span className="rounded-full border border-cyan-400/35 bg-cyan-400/15 px-2.5 py-0.5 font-mono text-[10px] font-semibold text-cyan-200">
                    9:16 with Cam
                  </span>
                  <span className="font-mono text-xs text-zinc-300">
                    Frame @ {formatSeconds(startSec)}
                  </span>
                </div>
                <h3 className="mt-1.5 truncate text-sm font-semibold text-[#F5F5FA]">
                  Free-Form Webcam Crop — {clipTitle}
                </h3>
              </div>

              <button
                type="button"
                onClick={onCancel}
                aria-label="Close webcam crop modal"
                className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full border border-white/[0.1] bg-white/[0.05] text-zinc-300 transition-colors hover:bg-white/[0.12] hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            {/* Body */}
            {loading ? (
              <div className="flex flex-col items-center justify-center py-20 text-center">
                <Loader2 className="h-8 w-8 animate-spin text-cyan-300" />
                <p className="mt-3 text-sm font-medium text-[#F5F5FA]">
                  Capturing video frame at {formatSeconds(startSec)}...
                </p>
                <p className="mt-1 text-xs text-zinc-300">
                  Grabbing a single screenshot so you can frame your facecam accurately.
                </p>
              </div>
            ) : error ? (
              <div className="py-12 text-center space-y-3">
                <p className="text-sm font-semibold text-rose-300">
                  Could not capture frame preview
                </p>
                <p className="mx-auto max-w-md text-xs text-zinc-300">{error}</p>
                <div className="flex justify-center gap-2 pt-2">
                  <button
                    type="button"
                    onClick={onCancel}
                    className="rounded-full border border-white/[0.12] bg-white/[0.06] px-4 py-1.5 text-xs font-medium text-zinc-200 hover:bg-white/[0.12]"
                  >
                    Cancel
                  </button>
                  <button
                    type="button"
                    onClick={() => onConfirm({ ...crop, cam_out_h: camOutH })}
                    className="rounded-full studio-accent-pill px-4 py-1.5 text-xs font-semibold text-white"
                  >
                    Export With Default Crop
                  </button>
                </div>
              </div>
            ) : frame ? (
              <div className="mt-4 grid grid-cols-1 gap-6 lg:grid-cols-[1fr_230px] items-center">
                {/* Interactive Free-Form Screenshot Stage */}
                <div className="space-y-2.5">
                  <div className="flex items-center justify-between text-xs text-zinc-300">
                    <span className="inline-flex items-center gap-1.5">
                      <Move className="h-3.5 w-3.5 text-cyan-300" />
                      <span>Drag box, edges, or corners freely to select any webcam shape</span>
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        const def = buildDefaultCrop(imgW, imgH);
                        setCrop(def);
                        setCamOutH(computeNaturalCamOutH(def, imgW, imgH));
                      }}
                      className="inline-flex items-center gap-1 rounded-full border border-white/[0.1] bg-white/[0.05] px-2.5 py-1 text-[11px] font-medium text-zinc-300 hover:text-white"
                    >
                      <RotateCcw className="h-3 w-3" />
                      <span>Reset</span>
                    </button>
                  </div>

                  <div className="flex justify-center rounded-2xl border border-white/[0.09] bg-black/50 p-2">
                    <div
                      ref={stageRef}
                      className="relative select-none overflow-hidden rounded-xl"
                      style={{ aspectRatio: `${imgW} / ${imgH}`, maxHeight: "54vh", width: "100%" }}
                    >
                      <img
                        src={frame.data_url}
                        alt="Video frame preview"
                        draggable={false}
                        className="h-full w-full object-contain pointer-events-none select-none"
                      />

                      {/* Free-Form Crop Box */}
                      <div
                        onPointerDown={startMove}
                        style={{
                          left: `${crop.x * 100}%`,
                          top: `${crop.y * 100}%`,
                          width: `${crop.w * 100}%`,
                          height: `${crop.h * 100}%`,
                          boxShadow: "0 0 0 9999px rgba(4, 4, 8, 0.58)",
                        }}
                        className="absolute cursor-move rounded-lg border-2 border-cyan-300 shadow-[0_0_16px_rgba(6,182,212,0.5)]"
                      >
                        <span className="pointer-events-none absolute left-1.5 top-1.5 rounded-full bg-black/75 px-2 py-0.5 font-mono text-[10px] font-semibold text-cyan-200">
                          CAM • {cropPxW}×{cropPxH}
                        </span>

                        {/* 4 Corner Handles */}
                        <div
                          onPointerDown={startResize("nw")}
                          className="absolute -left-1.5 -top-1.5 h-3.5 w-3.5 cursor-nwse-resize rounded-full border border-black bg-cyan-300"
                        />
                        <div
                          onPointerDown={startResize("ne")}
                          className="absolute -right-1.5 -top-1.5 h-3.5 w-3.5 cursor-nesw-resize rounded-full border border-black bg-cyan-300"
                        />
                        <div
                          onPointerDown={startResize("sw")}
                          className="absolute -bottom-1.5 -left-1.5 h-3.5 w-3.5 cursor-nesw-resize rounded-full border border-black bg-cyan-300"
                        />
                        <div
                          onPointerDown={startResize("se")}
                          className="absolute -bottom-1.5 -right-1.5 h-3.5 w-3.5 cursor-nwse-resize rounded-full border border-black bg-cyan-300"
                        />

                        {/* 4 Independent Edge Handles */}
                        <div
                          onPointerDown={startResize("n")}
                          className="absolute left-1/2 -top-1.5 h-2.5 w-7 -translate-x-1/2 cursor-ns-resize rounded-full border border-black bg-white"
                        />
                        <div
                          onPointerDown={startResize("s")}
                          className="absolute left-1/2 -bottom-1.5 h-2.5 w-7 -translate-x-1/2 cursor-ns-resize rounded-full border border-black bg-white"
                        />
                        <div
                          onPointerDown={startResize("w")}
                          className="absolute -left-1.5 top-1/2 h-7 w-2.5 -translate-y-1/2 cursor-ew-resize rounded-full border border-black bg-white"
                        />
                        <div
                          onPointerDown={startResize("e")}
                          className="absolute -right-1.5 top-1/2 h-7 w-2.5 -translate-y-1/2 cursor-ew-resize rounded-full border border-black bg-white"
                        />
                      </div>
                    </div>
                  </div>
                </div>

                {/* Live 9:16 Dynamic Split Preview + Optional Cam Height Slider */}
                <div className="flex flex-col items-center space-y-2.5">
                  <span className="font-mono text-[11px] font-semibold text-zinc-300">
                    Live 9:16 Preview
                  </span>
                  <div className="overflow-hidden rounded-2xl border border-white/[0.14] bg-black shadow-glass">
                    <canvas
                      ref={previewCanvasRef}
                      width={180}
                      height={320}
                      className="block h-[320px] w-[180px]"
                    />
                  </div>
                  <span className="font-mono text-[10px] text-zinc-300">
                    Cam 1080×{camOutH} • Game 1080×{gameOutH}
                  </span>

                  <label className="w-full space-y-1 rounded-2xl border border-white/[0.08] bg-black/35 px-3 py-2">
                    <div className="flex items-center justify-between font-mono text-[10px] text-zinc-300">
                      <span>Cam Height</span>
                      <button
                        type="button"
                        onClick={() => setCamOutH(computeNaturalCamOutH(crop, imgW, imgH))}
                        className="text-zinc-400 hover:text-white"
                        title="Match webcam selection's natural aspect ratio"
                      >
                        Auto
                      </button>
                    </div>
                    <input
                      type="range"
                      min={MIN_CAM_OUT_H}
                      max={MAX_CAM_OUT_H}
                      step={2}
                      value={camOutH}
                      onChange={(e) =>
                        setCamOutH(roundEvenClamped(parseInt(e.target.value, 10), MIN_CAM_OUT_H, MAX_CAM_OUT_H))
                      }
                      aria-label="Webcam split height"
                      style={{
                        background: `linear-gradient(to right, #ffffff ${((camOutH - MIN_CAM_OUT_H) / (MAX_CAM_OUT_H - MIN_CAM_OUT_H)) * 100}%, rgba(255,255,255,0.2) ${((camOutH - MIN_CAM_OUT_H) / (MAX_CAM_OUT_H - MIN_CAM_OUT_H)) * 100}%)`,
                      }}
                      className="mono-slider w-full"
                    />
                  </label>
                </div>
              </div>
            ) : null}

            {/* Footer */}
            {!loading && !error && (
              <div className="mt-5 flex items-center justify-end gap-2.5 border-t border-white/[0.08] pt-3.5">
                <button
                  type="button"
                  onClick={onCancel}
                  className="rounded-full border border-white/[0.12] bg-white/[0.05] px-4 py-2 text-xs font-medium text-zinc-200 transition-colors hover:bg-white/[0.1]"
                >
                  Cancel
                </button>
                <button
                  type="button"
                  onClick={() => onConfirm({ ...crop, cam_out_h: camOutH })}
                  className="inline-flex items-center gap-1.5 rounded-full studio-accent-pill px-5 py-2 text-xs font-semibold text-white shadow-[0_0_24px_-6px_rgba(236,72,153,0.75)] transition-transform hover:scale-[1.02]"
                >
                  <Clapperboard className="h-3.5 w-3.5" />
                  <span>Confirm &amp; Export</span>
                </button>
              </div>
            )}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
