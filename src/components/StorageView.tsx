import { useEffect, useRef } from "react";
import { motion } from "framer-motion";
import {
  Calendar,
  Clock,
  FileAudio,
  FileText,
  FolderOpen,
  HardDrive,
  LogOut,
  Play,
  Trash2,
} from "lucide-react";
import {
  formatBytes,
  formatHumanDuration,
  formatSeconds,
  type LibraryOverview,
  type NavLayout,
} from "../types";

interface StorageViewProps {
  overview: LibraryOverview | null;
  activeSessionId: string | null;
  navLayout?: NavLayout;
  isProcessing: boolean;
  loadThumbnails: boolean;
  onRefresh: () => void;
  onRevealFolder: () => void;
  onLoadSession: (id: string) => void;
  onUnloadSession: () => void;
  onDeleteSession: (id: string) => void;
  onEnsureThumbnail: (id: string) => void;
}

export function StorageView({
  overview,
  activeSessionId,
  navLayout = "top",
  isProcessing,
  loadThumbnails,
  onRevealFolder,
  onLoadSession,
  onUnloadSession,
  onDeleteSession,
  onEnsureThumbnail,
}: StorageViewProps) {
  const entries = overview?.entries ?? [];
  const totalAudio = overview?.total_audio_bytes ?? 0;
  const totalTranscripts = overview?.total_transcript_bytes ?? 0;
  const totalBytes = totalAudio + totalTranscripts;

  const requestedThumbIds = useRef<Set<string>>(new Set());

  useEffect(() => {
    if (!loadThumbnails) return;
    for (const entry of entries) {
      const isYouTube = entry.source_kind === "youtube" || Boolean(entry.video_id);
      if (isYouTube && !entry.thumbnail_url && !requestedThumbIds.current.has(entry.id)) {
        requestedThumbIds.current.add(entry.id);
        onEnsureThumbnail(entry.id);
      }
    }
  }, [entries, loadThumbnails, onEnsureThumbnail]);

  if (entries.length === 0) {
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
            <HardDrive className="h-6 w-6 text-cyan-300" />
          </div>
          <h3 className="mt-4 text-xl font-semibold text-[#F5F5FA]">Library Is Empty</h3>
          <p className="mt-2 max-w-md text-sm leading-relaxed text-zinc-300">
            Processed streams and local media are saved here automatically so duplicate links load instantly.
          </p>
          <button
            type="button"
            onClick={onRevealFolder}
            className="mt-6 inline-flex h-11 items-center gap-2 rounded-full border border-white/[0.12] bg-white/[0.06] px-5 text-sm font-medium text-[#F5F5FA] transition-colors hover:border-white/25 hover:bg-white/[0.12]"
          >
            <FolderOpen className="h-4 w-4 text-pink-300" />
            <span>Reveal Folder</span>
          </button>
        </div>
      </motion.div>
    );
  }

  return (
    <motion.div
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      className={`mx-auto w-full max-w-[1680px] space-y-6 py-4 ${
        navLayout === "left" ? "pl-[256px] pr-8" : "px-8"
      }`}
    >
      {/* Summary Header Card */}
      <div className="space-y-5 rounded-3xl glass-panel p-6 shadow-glass">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            <div className="flex h-11 w-11 items-center justify-center rounded-2xl border border-cyan-400/25 bg-cyan-400/10">
              <HardDrive className="h-5 w-5 text-cyan-300" />
            </div>
            <div>
              <h2 className="text-xl font-semibold text-[#F5F5FA]">
                Persistent Media Library
              </h2>
              <p className="text-xs text-[#A1A1B5]">
                Cached audio, transcripts, thumbnails, and clip sessions stored locally for instant reload
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={onRevealFolder}
            className="inline-flex h-11 items-center gap-2 rounded-full border border-white/[0.12] bg-white/[0.06] px-5 text-sm font-medium text-[#F5F5FA] transition-colors hover:border-white/25 hover:bg-white/[0.12]"
          >
            <FolderOpen className="h-4 w-4 text-pink-300" />
            <span>Reveal Folder</span>
          </button>
        </div>

        {/* Prominent Stats Grid */}
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
          <div className="rounded-2xl border border-white/[0.08] bg-black/30 px-4 py-3.5">
            <div className="text-xs font-medium text-zinc-400">Total Disk Usage</div>
            <div className="mt-1 text-xl font-semibold tabular-nums text-[#F5F5FA]">
              {formatBytes(totalBytes)}
            </div>
          </div>
          <div className="rounded-2xl border border-indigo-400/20 bg-indigo-500/10 px-4 py-3.5">
            <div className="text-xs font-medium text-indigo-200/80">Audio Size</div>
            <div className="mt-1 text-xl font-semibold tabular-nums text-indigo-100">
              {formatBytes(totalAudio)}
            </div>
          </div>
          <div className="rounded-2xl border border-cyan-400/20 bg-cyan-400/10 px-4 py-3.5">
            <div className="text-xs font-medium text-cyan-200/80">Transcripts Size</div>
            <div className="mt-1 text-xl font-semibold tabular-nums text-cyan-100">
              {formatBytes(totalTranscripts)}
            </div>
          </div>
          <div className="rounded-2xl border border-white/[0.08] bg-black/30 px-4 py-3.5">
            <div className="text-xs font-medium text-zinc-400">Saved Sessions</div>
            <div className="mt-1 text-xl font-semibold tabular-nums text-[#F5F5FA]">
              {entries.length}
            </div>
          </div>
        </div>
      </div>

      {/* Saved Sessions List */}
      <div className="space-y-4">
          {entries.map((entry) => {
            const isLoaded = activeSessionId === entry.id;
            const isYouTube = entry.source_kind === "youtube" || Boolean(entry.video_id);
            const showThumbSlot = loadThumbnails && (Boolean(entry.thumbnail_url) || isYouTube);

            return (
              <div
                key={entry.id}
                className={`flex flex-wrap items-center justify-between gap-5 rounded-3xl glass-panel p-6 shadow-glass transition-colors ${
                  isLoaded ? "border-emerald-400/40 bg-emerald-950/10" : "hover:border-white/20"
                }`}
              >
                <div className="flex min-w-0 flex-1 items-center gap-5">
                  {showThumbSlot &&
                    (entry.thumbnail_url ? (
                      <img
                        src={entry.thumbnail_url}
                        alt={entry.title}
                        loading="lazy"
                        className="h-20 w-36 shrink-0 rounded-2xl border border-white/10 object-cover shadow-sm"
                      />
                    ) : (
                      <div
                        aria-hidden
                        className="h-20 w-36 shrink-0 animate-pulse rounded-2xl border border-white/10 bg-white/[0.06]"
                      />
                    ))}

                  <div className="min-w-0 flex-1 space-y-2.5">
                    <div className="flex flex-wrap items-center gap-2.5">
                      <h3 className="truncate text-xl font-semibold text-[#F5F5FA] max-w-2xl">
                        {entry.title}
                      </h3>
                      {isLoaded && (
                        <span className="inline-flex items-center gap-1.5 rounded-full border border-emerald-400/40 bg-emerald-500/20 px-3 py-0.5 text-xs font-semibold text-emerald-200">
                          <span className="h-1.5 w-1.5 rounded-full bg-emerald-400" />
                          <span>Loaded</span>
                        </span>
                      )}
                    </div>

                    <div className="flex flex-wrap items-center gap-2 text-xs font-medium tabular-nums text-[#A1A1B5]">
                      <span className="rounded-full border border-white/[0.1] bg-white/[0.05] px-3 py-1 uppercase text-cyan-200">
                        {entry.source_kind}
                      </span>

                      <span className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.08] bg-black/30 px-3 py-1">
                        <FileAudio className="h-3.5 w-3.5 text-indigo-300" />
                        <span>
                          {entry.has_audio ? formatBytes(entry.audio_size_bytes) : "Audio deleted"}
                        </span>
                      </span>

                      <span className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.08] bg-black/30 px-3 py-1">
                        <FileText className="h-3.5 w-3.5 text-cyan-300" />
                        <span>
                          {entry.segments_count} segs • {entry.clips_count} clips
                        </span>
                      </span>

                      {entry.total_duration > 0 && (
                        <span className="rounded-full border border-white/[0.08] bg-black/30 px-3 py-1">
                          Media {formatSeconds(entry.total_duration)}
                        </span>
                      )}

                      <span className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.08] bg-black/30 px-3 py-1 text-emerald-200">
                        <Clock className="h-3.5 w-3.5" />
                        <span>Processed in {formatHumanDuration(entry.timing.total_secs)}</span>
                      </span>

                      <span className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.08] bg-black/30 px-3 py-1 text-zinc-400">
                        <Calendar className="h-3.5 w-3.5" />
                        <span>{entry.created_at}</span>
                      </span>
                    </div>
                  </div>
                </div>

                <div className="flex shrink-0 flex-wrap items-center gap-2.5">
                  {isLoaded ? (
                    <button
                      type="button"
                      disabled={isProcessing}
                      onClick={onUnloadSession}
                      title="Clear this session from memory without deleting files on disk"
                      className="inline-flex h-11 items-center gap-2 rounded-full border border-white/[0.16] bg-white/[0.08] px-5 text-sm font-semibold text-[#F5F5FA] transition-colors hover:border-white/30 hover:bg-white/[0.14] disabled:opacity-45"
                    >
                      <LogOut className="h-4 w-4 text-zinc-300" />
                      <span>Unload Session</span>
                    </button>
                  ) : (
                    <button
                      type="button"
                      disabled={isProcessing}
                      onClick={() => onLoadSession(entry.id)}
                      className="inline-flex h-11 items-center gap-2 rounded-full studio-accent-pill px-5 text-sm font-semibold text-white shadow-[0_0_24px_-6px_rgba(236,72,153,0.65)] transition-transform hover:scale-[1.02] disabled:opacity-45"
                    >
                      <Play className="h-4 w-4 fill-current" />
                      <span>Load Session</span>
                    </button>
                  )}

                  <button
                    type="button"
                    disabled={isProcessing}
                    onClick={() => onDeleteSession(entry.id)}
                    title="Delete entire saved session folder"
                    className="inline-flex h-11 items-center gap-2 rounded-full border border-white/[0.1] bg-white/[0.05] px-4 text-sm font-medium text-[#A1A1B5] transition-colors hover:border-rose-400/45 hover:text-rose-300 disabled:opacity-45 disabled:pointer-events-none"
                  >
                    <Trash2 className="h-4 w-4" />
                    <span>Delete Session</span>
                  </button>
                </div>
              </div>
            );
          })}
      </div>
    </motion.div>
  );
}
