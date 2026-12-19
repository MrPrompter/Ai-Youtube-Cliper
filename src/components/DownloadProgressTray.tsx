import { AnimatePresence, motion } from "framer-motion";
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  Loader2,
  X,
  XCircle,
} from "lucide-react";
import { formatBytes, type DownloadProgressPayload } from "../types";

interface DownloadProgressTrayProps {
  downloads: DownloadProgressPayload[];
  onDismiss: (id: string) => void;
}

export function DownloadProgressTray({
  downloads,
  onDismiss,
}: DownloadProgressTrayProps) {
  return (
    <AnimatePresence mode="popLayout">
      {downloads.map((item) => {
        const isActive =
          item.status === "starting" ||
          item.status === "downloading" ||
          item.status === "processing";
        const isDone = item.status === "completed";
        const isError = item.status === "error";
        const isCancelled = item.status === "cancelled";
        const isIndeterminate =
          item.status === "starting" ||
          (item.status === "downloading" && item.progress <= 0);

        const clampedPct = Math.min(100, Math.max(0, item.progress));

        const sizeLabel =
          item.downloaded_bytes !== null && item.downloaded_bytes > 0
            ? item.total_bytes !== null && item.total_bytes > 0
              ? `${formatBytes(item.downloaded_bytes)} / ${formatBytes(item.total_bytes)}`
              : formatBytes(item.downloaded_bytes)
            : null;

        return (
          <motion.div
            key={item.id}
            layout
            initial={{ opacity: 0, x: 24, scale: 0.96 }}
            animate={{ opacity: 1, x: 0, scale: 1 }}
            exit={{ opacity: 0, x: 24, scale: 0.95 }}
            transition={{ duration: 0.2 }}
            className="pointer-events-auto relative overflow-hidden rounded-3xl glass-capsule px-4 py-3 shadow-glass"
          >
            <div className="flex items-start gap-2.5">
              <div className="mt-0.5 shrink-0">
                {isDone ? (
                  <CheckCircle2 className="h-4 w-4 text-emerald-400" />
                ) : isError ? (
                  <XCircle className="h-4 w-4 text-rose-400" />
                ) : isCancelled ? (
                  <AlertTriangle className="h-4 w-4 text-amber-400" />
                ) : item.status === "processing" || item.status === "starting" ? (
                  <Loader2 className="h-4 w-4 animate-spin text-cyan-300" />
                ) : (
                  <Download className="h-4 w-4 text-cyan-300" />
                )}
              </div>

              <div className="min-w-0 flex-1">
                <div className="flex items-center justify-between gap-2">
                  <p className="truncate text-xs font-semibold text-[#F5F5FA]">
                    {item.title || "Download"}
                  </p>
                  <span
                    className={`shrink-0 font-mono text-[11px] font-semibold ${
                      isDone
                        ? "text-emerald-300"
                        : isError
                          ? "text-rose-300"
                          : isCancelled
                            ? "text-amber-300"
                            : "text-cyan-300"
                    }`}
                  >
                    {isDone
                      ? "100%"
                      : isError
                        ? "Failed"
                        : isCancelled
                          ? "Stopped"
                          : isIndeterminate
                            ? "..."
                            : `${clampedPct.toFixed(0)}%`}
                  </span>
                </div>

                {/* Live Download Telemetry */}
                <div className="mt-1.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 font-mono text-[10px] text-[#A1A1B5]">
                  {sizeLabel ? (
                    <span>{sizeLabel}</span>
                  ) : (
                    <span className="truncate max-w-full">{item.message}</span>
                  )}
                  {item.speed && isActive && (
                    <span className="text-cyan-200">{item.speed}</span>
                  )}
                  {item.eta && isActive && (
                    <span className="text-zinc-400">ETA {item.eta}</span>
                  )}
                </div>
              </div>

              {!isActive && (
                <button
                  type="button"
                  onClick={() => onDismiss(item.id)}
                  aria-label="Dismiss download notification"
                  className="rounded-full p-1 text-zinc-400 transition-colors hover:bg-white/[0.08] hover:text-[#F5F5FA]"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              )}
            </div>
          </motion.div>
        );
      })}
    </AnimatePresence>
  );
}
