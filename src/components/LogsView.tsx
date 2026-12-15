import { useEffect, useMemo, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { motion } from "framer-motion";
import {
  Activity,
  AlertTriangle,
  ArrowDown,
  Copy,
  Download,
  ExternalLink,
  Image as ImageIcon,
  LayoutPanelLeft,
  Moon,
  Palette,
  PanelTop,
  RefreshCw,
  ShieldAlert,
  Sparkles,
  Terminal,
  Trash2,
} from "lucide-react";
import { useTauriCommand } from "../hooks/useTauriCommand";
import {
  formatReadableLogTime,
  type ActionResponse,
  type AppTheme,
  type AppUpdateReport,
  type CmdLogLine,
  type LogEntry,
  type NavLayout,
} from "../types";

interface LogsViewProps {
  entries: LogEntry[];
  cmdLogs: CmdLogLine[];
  theme: AppTheme;
  onChangeTheme: (theme: AppTheme) => void;
  navLayout: NavLayout;
  onChangeNavLayout: (layout: NavLayout) => void;
  loadThumbnails: boolean;
  onChangeLoadThumbnails: (val: boolean) => void;
  updatingApp: boolean;
  appUpdateReport: AppUpdateReport | null;
  appUpdateError: string | null;
  onUpdateApp: () => void;
  onCopyDiagnostics: () => void;
  onClear: () => void;
  onReprobe: () => void;
  onToast: (title: string, variant?: "info" | "success" | "warning" | "error", description?: string) => void;
}

function dedupeEntries(list: LogEntry[]): LogEntry[] {
  const out: LogEntry[] = [];
  const seenKeys = new Set<string>();
  for (const item of list) {
    const prev = out[out.length - 1];
    if (prev && prev.level === item.level && prev.message === item.message) {
      out[out.length - 1] = item;
      continue;
    }
    if (item.event_key) {
      const composite = `${item.event_key}::${item.level}::${item.message}`;
      if (seenKeys.has(composite)) {
        continue;
      }
      seenKeys.add(composite);
    }
    out.push(item);
  }
  return out;
}

function sourceTagStyle(source: string): string {
  switch (source) {
    case "CMD":
      return "text-fuchsia-300 border-fuchsia-400/30 bg-fuchsia-500/10";
    case "YT-DLP":
      return "text-amber-300 border-amber-400/30 bg-amber-500/10";
    case "WHISPER":
      return "text-cyan-300 border-cyan-400/30 bg-cyan-500/10";
    case "FFMPEG":
      return "text-indigo-300 border-indigo-400/30 bg-indigo-500/10";
    default:
      return "text-emerald-300 border-emerald-400/30 bg-emerald-500/10";
  }
}

export function LogsView({
  entries,
  cmdLogs,
  theme,
  onChangeTheme,
  navLayout,
  onChangeNavLayout,
  loadThumbnails,
  onChangeLoadThumbnails,
  updatingApp,
  appUpdateReport,
  appUpdateError,
  onUpdateApp,
  onCopyDiagnostics,
  onClear,
  onReprobe,
  onToast,
}: LogsViewProps) {
  const { execute: runAction, loading: actionLoading } = useTauriCommand<
    ActionResponse,
    { action: string; payload?: Record<string, unknown> }
  >("invoke_action");

  const terminalRef = useRef<HTMLDivElement | null>(null);
  const [autoScroll, setAutoScroll] = useState(true);

  const deduped = useMemo(() => dedupeEntries(entries), [entries]);
  const dedupedCmdLogs = useMemo(() => {
    const out: CmdLogLine[] = [];
    for (const item of cmdLogs) {
      const prev = out[out.length - 1];
      if (prev && prev.source === item.source && prev.line === item.line) {
        continue;
      }
      out.push(item);
    }
    return out;
  }, [cmdLogs]);

  const problemEntries = deduped.filter(
    (e) => e.level === "WARN" || e.level === "ERROR" || e.level === "CRASH"
  );

  useEffect(() => {
    if (autoScroll && terminalRef.current) {
      terminalRef.current.scrollTop = terminalRef.current.scrollHeight;
    }
  }, [autoScroll, dedupedCmdLogs.length]);

  const handleTerminalScroll = () => {
    const el = terminalRef.current;
    if (!el) return;
    const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    setAutoScroll(distanceFromBottom <= 28);
  };

  const handleResumeAutoScroll = () => {
    setAutoScroll(true);
    if (terminalRef.current) {
      terminalRef.current.scrollTop = terminalRef.current.scrollHeight;
    }
  };

  const handleVerifyEngine = async () => {
    try {
      const res = await runAction({
        action: "backend_health_snapshot",
        payload: { source: "activity_logs" },
      });
      onToast("Engine Check Passed", "success", res.message);
      onReprobe();
    } catch (err) {
      onToast("Check Failed", "error", err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <motion.div
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      className="mx-auto w-full max-w-6xl space-y-4 pb-8"
    >
      {/* Appearance & Preferences Card */}
      <div className="space-y-4 rounded-3xl glass-panel p-5 shadow-glass">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            <div className="flex h-9 w-9 items-center justify-center rounded-2xl border border-white/[0.1] bg-white/[0.05]">
              <Palette className="h-4 w-4 text-cyan-300" />
            </div>
            <h3 className="text-sm font-semibold text-[#F5F5FA]">Appearance</h3>
          </div>

          <div className="inline-flex items-center gap-1 rounded-full border border-white/[0.1] bg-black/35 p-1">
            <button
              type="button"
              onClick={() => onChangeTheme("vibe")}
              className={`inline-flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-xs font-semibold transition-colors ${
                theme === "vibe"
                  ? "studio-accent-pill text-white"
                  : "text-zinc-300 hover:text-[#F5F5FA]"
              }`}
            >
              <Sparkles className="h-3.5 w-3.5" />
              <span>Vibe Mode</span>
            </button>
            <button
              type="button"
              onClick={() => onChangeTheme("dark")}
              className={`inline-flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-xs font-semibold transition-colors ${
                theme === "dark"
                  ? "bg-white text-[#09090B]"
                  : "text-zinc-300 hover:text-[#F5F5FA]"
              }`}
            >
              <Moon className="h-3.5 w-3.5" />
              <span>Dark Mode</span>
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-4 border-t border-white/[0.07] pt-4">
          <div className="flex items-center gap-3">
            <div className="flex h-9 w-9 items-center justify-center rounded-2xl border border-white/[0.1] bg-white/[0.05]">
              <PanelTop className="h-4 w-4 text-cyan-300" />
            </div>
            <h3 className="text-sm font-semibold text-[#F5F5FA]">Navigation Layout</h3>
          </div>

          <div className="inline-flex items-center gap-1 rounded-full border border-white/[0.1] bg-black/35 p-1">
            <button
              type="button"
              onClick={() => onChangeNavLayout("top")}
              className={`inline-flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-xs font-semibold transition-colors ${
                navLayout === "top"
                  ? "studio-accent-pill text-white"
                  : "text-zinc-300 hover:text-[#F5F5FA]"
              }`}
            >
              <PanelTop className="h-3.5 w-3.5" />
              <span>Top Bar</span>
            </button>
            <button
              type="button"
              onClick={() => onChangeNavLayout("left")}
              className={`inline-flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-xs font-semibold transition-colors ${
                navLayout === "left"
                  ? "bg-white text-[#09090B]"
                  : "text-zinc-300 hover:text-[#F5F5FA]"
              }`}
            >
              <LayoutPanelLeft className="h-3.5 w-3.5" />
              <span>Left Corner List</span>
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-4 border-t border-white/[0.07] pt-4">
          <div className="flex items-center gap-3">
            <div className="flex h-9 w-9 items-center justify-center rounded-2xl border border-white/[0.1] bg-white/[0.05]">
              <ImageIcon className="h-4 w-4 text-cyan-300" />
            </div>
            <h3 className="text-sm font-semibold text-[#F5F5FA]">Load Video Thumbnails</h3>
          </div>

          <button
            type="button"
            role="switch"
            aria-checked={loadThumbnails}
            onClick={() => onChangeLoadThumbnails(!loadThumbnails)}
            className={`inline-flex items-center gap-2 rounded-full border px-4 py-1.5 text-xs font-semibold transition-colors ${
              loadThumbnails
                ? "border-emerald-400/40 bg-emerald-500/15 text-emerald-200 hover:bg-emerald-500/25"
                : "border-white/[0.12] bg-white/[0.05] text-zinc-300 hover:bg-white/[0.1]"
            }`}
          >
            <span
              className={`h-2 w-2 rounded-full ${
                loadThumbnails ? "bg-emerald-400" : "bg-zinc-500"
              }`}
            />
            <span>{loadThumbnails ? "ON" : "OFF"}</span>
          </button>
        </div>
      </div>

      {/* Action Bar */}
      <div className="space-y-3 rounded-3xl glass-panel p-5 shadow-glass">
        <div className="flex flex-wrap items-center justify-end gap-2">
          {(() => {
              const hasRealError =
                Boolean(appUpdateError) ||
                Boolean(appUpdateReport?.summary.toLowerCase().includes("failed"));
              const hasUpdate = Boolean(appUpdateReport?.app_update_available);
              const isCheckedClean = Boolean(appUpdateReport) && !hasUpdate && !hasRealError;
              const btnTone = hasRealError
                ? "border-rose-500/40 bg-rose-500/15 text-rose-200 hover:bg-rose-500/25"
                : hasUpdate
                  ? "border-amber-400/40 bg-amber-500/15 text-amber-200 hover:bg-amber-500/25"
                  : isCheckedClean
                    ? "border-emerald-400/35 bg-emerald-500/10 text-emerald-200 hover:bg-emerald-500/20"
                    : "border-white/[0.12] bg-white/[0.05] text-[#F5F5FA] hover:bg-white/[0.1]";

              return (
                <button
                  type="button"
                  onClick={onUpdateApp}
                  disabled={updatingApp}
                  title="Update yt-dlp and check GitHub Releases for app updates"
                  className={`inline-flex items-center gap-1.5 rounded-full border px-3.5 py-1.5 text-xs font-medium transition-colors disabled:opacity-50 ${btnTone}`}
                >
                  {updatingApp ? (
                    <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Download className="h-3.5 w-3.5" />
                  )}
                  <span>{updatingApp ? "Checking Updates..." : "Update App"}</span>
                </button>
              );
            })()}

            <button
              type="button"
              onClick={handleVerifyEngine}
              disabled={actionLoading}
              className="inline-flex items-center gap-1.5 rounded-full border border-cyan-400/30 bg-cyan-400/10 px-3.5 py-1.5 text-xs font-medium text-cyan-200 transition-colors hover:bg-cyan-400/20 disabled:opacity-50"
            >
              {actionLoading ? (
                <RefreshCw className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Activity className="h-3.5 w-3.5" />
              )}
              <span>Verify Engine</span>
            </button>

            <button
              type="button"
              onClick={onCopyDiagnostics}
              className="inline-flex items-center gap-1.5 rounded-full studio-accent-pill px-4 py-1.5 text-xs font-semibold text-white transition-transform hover:scale-[1.02]"
            >
              <Copy className="h-3.5 w-3.5" />
              <span>Copy Diagnostics</span>
            </button>

            <button
              type="button"
              onClick={onClear}
              className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.1] bg-white/[0.05] px-3.5 py-1.5 text-xs font-medium text-[#F5F5FA] transition-colors hover:bg-white/[0.1]"
            >
              <Trash2 className="h-3.5 w-3.5 text-rose-400" />
              <span>Clear</span>
            </button>
        </div>

        {(appUpdateReport || appUpdateError) && (
          <div
            className={`flex flex-wrap items-center justify-between gap-3 rounded-2xl border px-4 py-2.5 text-xs ${
              appUpdateError || appUpdateReport?.summary.toLowerCase().includes("failed")
                ? "border-rose-500/35 bg-rose-500/10 text-rose-200"
                : appUpdateReport?.app_update_available
                  ? "border-amber-400/35 bg-amber-500/10 text-amber-100"
                  : "border-emerald-400/30 bg-emerald-500/10 text-emerald-100"
            }`}
          >
            <div className="flex flex-wrap items-center gap-2">
              {appUpdateReport && (
                <span className="rounded-full border border-white/[0.12] bg-black/30 px-2 py-0.5 font-mono text-[10px] text-zinc-200">
                  v{appUpdateReport.app_current_version}
                </span>
              )}
              <span>{appUpdateError ?? appUpdateReport?.summary}</span>
            </div>
            {appUpdateReport?.app_update_available && appUpdateReport.release_url && (
              <button
                type="button"
                onClick={() => void openUrl(appUpdateReport.release_url!)}
                className="inline-flex items-center gap-1.5 rounded-full border border-amber-400/40 bg-amber-500/20 px-3 py-1 text-[11px] font-semibold text-amber-100 hover:bg-amber-500/30"
              >
                <ExternalLink className="h-3 w-3" />
                <span>Download Release</span>
              </button>
            )}
          </div>
        )}
      </div>

      {/* 2-Column Split Layout: Activity (Live CMD Feed) | Detected Problems & Issues */}
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
        {/* Left Panel: Live CMD-Style Activity Feed */}
        <div className="flex flex-col rounded-3xl glass-panel p-5 shadow-glass">
          <div className="mb-3 flex items-center justify-between border-b border-white/[0.07] pb-3">
            <div className="flex items-center gap-2">
              <Terminal className="h-4 w-4 text-cyan-300" />
              <h3 className="text-sm font-semibold text-[#F5F5FA]">Activity</h3>
            </div>
            <div className="flex items-center gap-2">
              {!autoScroll && (
                <button
                  type="button"
                  onClick={handleResumeAutoScroll}
                  className="inline-flex items-center gap-1 rounded-full border border-cyan-400/35 bg-cyan-400/15 px-2.5 py-0.5 font-mono text-[10px] font-semibold text-cyan-200 hover:bg-cyan-400/25"
                >
                  <ArrowDown className="h-3 w-3" />
                  <span>Resume Auto-Scroll</span>
                </button>
              )}
              <span className="font-mono text-[11px] text-zinc-400">
                1,500-line ring
              </span>
            </div>
          </div>

          {/* Crisp Dark Monospace CMD Terminal Viewer */}
          <div
            ref={terminalRef}
            onScroll={handleTerminalScroll}
            className="flex-1 min-h-[340px] max-h-[460px] overflow-y-auto rounded-2xl border border-white/[0.08] bg-[#06060A] p-3 font-mono text-[11px] leading-relaxed"
          >
            {dedupedCmdLogs.length === 0 ? (
              <div className="py-16 text-center text-zinc-400">
                Waiting for live command output...
              </div>
            ) : (
              <div className="space-y-1">
                {dedupedCmdLogs.map((item, idx) => {
                  const isErr = item.stream === "error";
                  const isWarn = item.stream === "warn";
                  const lineColor = isErr
                    ? "text-rose-300"
                    : isWarn
                      ? "text-amber-200"
                      : item.stream === "stderr"
                        ? "text-zinc-300"
                        : "text-zinc-100";

                  return (
                    <div
                      key={`${item.timestamp}-${item.source}-${idx}`}
                      className="flex items-start gap-2 break-words"
                    >
                      <span className="shrink-0 text-[10px] text-zinc-500 select-none">
                        {item.timestamp}
                      </span>
                      <span
                        className={`shrink-0 rounded border px-1.5 py-0 text-[10px] font-semibold ${sourceTagStyle(item.source)}`}
                      >
                        [{item.source}]
                      </span>
                      <span className={`min-w-0 flex-1 whitespace-pre-wrap ${lineColor}`}>
                        {item.line}
                      </span>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>

        {/* Right Panel: Detected Problems & Issues */}
        <div className="flex flex-col rounded-3xl glass-panel p-5 shadow-glass">
          <div className="mb-3 flex items-center justify-between border-b border-white/[0.07] pb-3">
            <div className="flex items-center gap-2">
              <ShieldAlert
                className={`h-4 w-4 ${problemEntries.length > 0 ? "text-rose-400" : "text-emerald-400"}`}
              />
              <h3 className="text-sm font-semibold text-[#F5F5FA]">Detected Problems &amp; Issues</h3>
            </div>
            <span className="text-xs font-medium text-zinc-300">
              Warnings • Errors • CUDA Fallbacks
            </span>
          </div>

          <div className="flex-1 space-y-2 max-h-[540px] overflow-y-auto pr-1">
            {problemEntries.length === 0 ? (
              <div className="flex flex-col items-center justify-center py-16 text-center">
                <AlertTriangle className="h-7 w-7 text-emerald-400/80" />
                <p className="mt-2.5 text-xs font-medium text-[#F5F5FA]">No Problems Detected</p>
                <p className="mt-1 max-w-xs text-xs text-zinc-300">
                  CUDA fallbacks, warnings, yt-dlp/FFmpeg failures, playback errors, React ErrorBoundary catches, and Rust panics appear here.
                </p>
              </div>
            ) : (
              problemEntries.map((entry, idx) => {
                const isCrash = entry.level === "CRASH";
                const isErr = entry.level === "ERROR";
                const badgeLabel = isCrash ? "Crash" : isErr ? "Error" : "Warning";
                const badgeStyle = isCrash
                  ? "border-fuchsia-400/45 bg-fuchsia-500/20 text-fuchsia-200"
                  : isErr
                    ? "border-rose-500/40 bg-rose-500/15 text-rose-300"
                    : "border-amber-400/35 bg-amber-400/15 text-amber-200";

                return (
                  <div
                    key={`${entry.timestamp}-err-${idx}`}
                    className="rounded-2xl border border-white/[0.07] bg-black/35 px-3.5 py-2.5"
                  >
                    <div className="flex flex-wrap items-baseline gap-2">
                      <span className="text-[11px] font-medium text-zinc-400">
                        {formatReadableLogTime(entry.timestamp)}
                      </span>
                      <span
                        className={`rounded-full border px-2 py-0.5 text-[10px] font-semibold ${badgeStyle}`}
                      >
                        {badgeLabel}
                      </span>
                      <span className="min-w-0 flex-1 break-words text-xs text-[#F5F5FA]">
                        {entry.message}
                      </span>
                    </div>
                    {entry.details && (
                      <pre className="mt-2 max-h-36 overflow-auto rounded-2xl border border-white/[0.06] bg-black/50 p-2.5 font-mono text-[10px] text-zinc-300">
                        {entry.details}
                      </pre>
                    )}
                  </div>
                );
              })
            )}
          </div>
        </div>
      </div>
    </motion.div>
  );
}
