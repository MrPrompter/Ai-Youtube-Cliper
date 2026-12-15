import { AnimatePresence, motion } from "framer-motion";
import { Headphones, Pause, Play, Square, Volume2 } from "lucide-react";
import { formatSeconds } from "../types";

interface AudioDockProps {
  mediaTitle: string;
  hasAudioPath: boolean;
  isPlaying: boolean;
  audioPositionSecs: number;
  totalDurationSecs: number;
  isProcessing: boolean;
  onPlayPause: () => void;
  onStopAudio: () => void;
  onStopPipeline: () => void;
}

export function AudioDock({
  mediaTitle,
  hasAudioPath,
  isPlaying,
  audioPositionSecs,
  totalDurationSecs,
  isProcessing,
  onPlayPause,
  onStopAudio,
  onStopPipeline,
}: AudioDockProps) {
  const visible = hasAudioPath || isProcessing;

  return (
    <AnimatePresence>
      {visible && (
        <motion.div
          initial={{ opacity: 0, y: 24, scale: 0.96 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          exit={{ opacity: 0, y: 20, scale: 0.96 }}
          transition={{ duration: 0.22 }}
          className="pointer-events-none fixed bottom-4 inset-x-0 z-30 flex justify-center px-4"
        >
          <div className="pointer-events-auto flex w-full max-w-2xl items-center justify-between gap-3 rounded-full glass-capsule px-3.5 py-2 shadow-omnibar">
            <div className="flex min-w-0 flex-1 items-center gap-2.5">
              <div
                className={`flex h-8 w-8 shrink-0 items-center justify-center rounded-full border ${
                  isPlaying
                    ? "border-white/40 bg-white/15 text-white"
                    : "border-white/[0.1] bg-white/[0.06] text-zinc-300"
                }`}
              >
                {isPlaying ? (
                  <Volume2 className="h-3.5 w-3.5" />
                ) : (
                  <Headphones className="h-3.5 w-3.5" />
                )}
              </div>

              <div className="min-w-0 flex-1">
                <div className="truncate text-xs font-semibold text-[#F5F5FA]">
                  {mediaTitle || "Loaded Audio"}
                </div>
                <div className="font-mono text-[10px] text-zinc-300">
                  {isPlaying
                    ? `${formatSeconds(audioPositionSecs)}${
                        totalDurationSecs > 0 ? ` / ${formatSeconds(totalDurationSecs)}` : ""
                      } • Playing`
                    : totalDurationSecs > 0
                      ? `${formatSeconds(totalDurationSecs)} • Ready (Space to play)`
                      : "Audio ready"}
                </div>
              </div>
            </div>

            <div className="flex shrink-0 items-center gap-1.5">
              {hasAudioPath && (
                <>
                  <button
                    type="button"
                    onClick={onPlayPause}
                    className="inline-flex h-8 items-center gap-1.5 rounded-full bg-white px-3.5 text-xs font-semibold text-[#0A0A0F] transition-colors hover:bg-zinc-200"
                  >
                    {isPlaying ? (
                      <>
                        <Pause className="h-3 w-3 fill-current" />
                        <span>Pause</span>
                      </>
                    ) : (
                      <>
                        <Play className="h-3 w-3 fill-current" />
                        <span>Play</span>
                      </>
                    )}
                  </button>

                  {isPlaying && (
                    <button
                      type="button"
                      onClick={onStopAudio}
                      className="flex h-8 w-8 items-center justify-center rounded-full border border-white/[0.1] bg-white/[0.06] text-[#F5F5FA] hover:bg-white/[0.12]"
                      title="Stop playback"
                    >
                      <Square className="h-3 w-3 fill-current" />
                    </button>
                  )}
                </>
              )}

              {isProcessing && (
                <button
                  type="button"
                  onClick={onStopPipeline}
                  className="inline-flex h-8 items-center gap-1.5 rounded-full bg-rose-500/90 px-3.5 text-xs font-semibold text-white hover:bg-rose-500"
                >
                  <Square className="h-3 w-3 fill-current" />
                  <span>Stop</span>
                </button>
              )}
            </div>
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
