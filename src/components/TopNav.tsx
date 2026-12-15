import { useEffect, useState } from "react";
import { motion } from "framer-motion";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Clapperboard,
  Copy,
  FileText,
  HardDrive,
  Minus,
  Scissors,
  Settings,
  Sparkles,
  Square,
  X,
} from "lucide-react";
import type { NavLayout, NavView } from "../types";

export interface NavCountsProps {
  activeView: NavView;
  onSelectView: (view: NavView) => void;
  isProcessing: boolean;
  segmentCount: number;
  clipsCount: number;
  storageCount: number;
  customCount: number;
  errorCount: number;
}

interface TopNavProps extends NavCountsProps {
  navLayout: NavLayout;
}

export const NAV_TABS: { id: NavView; label: string; icon: typeof Sparkles; shortcut: string }[] = [
  { id: "input", label: "Start", icon: Sparkles, shortcut: "1" },
  { id: "clips", label: "Clips", icon: Clapperboard, shortcut: "2" },
  { id: "custom", label: "Custom Clips", icon: Scissors, shortcut: "3" },
  { id: "transcript", label: "Transcript", icon: FileText, shortcut: "4" },
  { id: "storage", label: "Storage", icon: HardDrive, shortcut: "5" },
  { id: "logs", label: "Settings", icon: Settings, shortcut: "6" },
];

function getTabBadge(
  tabId: NavView,
  props: Pick<
    NavCountsProps,
    "isProcessing" | "segmentCount" | "clipsCount" | "storageCount" | "customCount" | "errorCount"
  >
): string | null {
  if (tabId === "input" && props.isProcessing) return "LIVE";
  if (tabId === "transcript" && props.segmentCount > 0) return String(props.segmentCount);
  if (tabId === "clips" && props.clipsCount > 0) return String(props.clipsCount);
  if (tabId === "storage" && props.storageCount > 0) return String(props.storageCount);
  if (tabId === "custom" && props.customCount > 0) return String(props.customCount);
  if (tabId === "logs" && props.errorCount > 0) return String(props.errorCount);
  return null;
}

const isTauriEnv = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export function TopNav({
  activeView,
  onSelectView,
  navLayout,
  isProcessing,
  segmentCount,
  clipsCount,
  storageCount,
  customCount,
  errorCount,
}: TopNavProps) {
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    if (!isTauriEnv()) return;
    let cancelled = false;
    let unlisten: (() => void) | undefined;

    try {
      const win = getCurrentWindow();
      const syncMax = async () => {
        try {
          if (!cancelled) setIsMaximized(await win.isMaximized());
        } catch {
          // Ignore
        }
      };

      void syncMax();
      void win
        .onResized(() => {
          void syncMax();
        })
        .then((fn) => {
          if (cancelled) {
            fn();
          } else {
            unlisten = fn;
          }
        })
        .catch(() => {});
    } catch {
      // Ignore outside Tauri
    }

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  return (
    <header
      data-tauri-drag-region
      className="relative z-40 grid h-16 shrink-0 select-none grid-cols-[auto_1fr_auto] items-center px-5"
    >
      {/* Left Column: Unified App Logo + Brand */}
      <div data-tauri-drag-region className="flex min-w-0 items-center gap-2.5 justify-self-start">
        <img
          data-tauri-drag-region
          src="/logo.png"
          alt="AI YouTube Cliper"
          draggable={false}
          className="h-8 w-8 shrink-0 rounded-lg shadow-[0_0_16px_-4px_rgba(255,30,60,0.65)]"
        />
        <span
          data-tauri-drag-region
          className="truncate text-[15px] font-bold tracking-tight text-[#F5F5FA]"
        >
          AI YouTube Cliper
        </span>
      </div>

      {/* Center Column: Scaled-Up Floating Glassmorphic Pill Switcher (or clean drag zone in Left mode) */}
      {navLayout === "top" ? (
        <nav className="justify-self-center flex items-center gap-1 rounded-full glass-panel p-1.5 shadow-glass">
          {NAV_TABS.map((tab) => {
            const Icon = tab.icon;
            const active = activeView === tab.id;
            const badge = getTabBadge(tab.id, {
              isProcessing,
              segmentCount,
              clipsCount,
              storageCount,
              customCount,
              errorCount,
            });

            return (
              <button
                key={tab.id}
                type="button"
                onClick={() => onSelectView(tab.id)}
                title={`${tab.label} (Ctrl+${tab.shortcut})`}
                className={`relative flex items-center gap-2 rounded-full px-5 py-2.5 text-[15px] font-medium whitespace-nowrap transition-colors ${
                  active ? "text-[#F5F5FA]" : "text-zinc-300 hover:text-[#F5F5FA]"
                }`}
              >
                {active && (
                  <motion.span
                    layoutId="studio-nav-pill"
                    transition={{ type: "spring", stiffness: 420, damping: 34 }}
                    className="absolute inset-0 rounded-full bg-white/[0.11] border border-white/[0.15] shadow-[inset_0_1px_0_rgba(255,255,255,0.2)]"
                  />
                )}
                <Icon
                  className={`relative z-10 h-[18px] w-[18px] ${
                    active ? "text-cyan-300" : "text-zinc-300"
                  }`}
                />
                <span className="relative z-10 hidden md:inline">{tab.label}</span>
                {badge && (
                  <span
                    className={`relative z-10 rounded-full px-2 py-0.5 tabular-nums text-[11px] font-semibold ${
                      tab.id === "logs" && errorCount > 0
                        ? "bg-rose-500/20 text-rose-300"
                        : tab.id === "input" && isProcessing
                          ? "bg-cyan-400/20 text-cyan-300"
                          : "bg-white/[0.09] text-zinc-200"
                    }`}
                  >
                    {badge}
                  </span>
                )}
              </button>
            );
          })}
        </nav>
      ) : (
        <div data-tauri-drag-region className="h-full w-full" />
      )}

      {/* Right Column: Minimal Window Controls */}
      <div className="justify-self-end flex items-center gap-1 rounded-full glass-panel p-1">
        <button
          type="button"
          onClick={() => void getCurrentWindow().minimize().catch(() => {})}
          aria-label="Minimize"
          className="flex h-7 w-7 items-center justify-center rounded-full text-zinc-300 transition-colors hover:bg-white/[0.09] hover:text-[#F5F5FA]"
        >
          <Minus className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() =>
            void getCurrentWindow()
              .toggleMaximize()
              .then(async () => setIsMaximized(await getCurrentWindow().isMaximized()))
              .catch(() => {})
          }
          aria-label={isMaximized ? "Restore" : "Maximize"}
          className="flex h-7 w-7 items-center justify-center rounded-full text-zinc-300 transition-colors hover:bg-white/[0.09] hover:text-[#F5F5FA]"
        >
          {isMaximized ? <Copy className="h-3 w-3" /> : <Square className="h-3 w-3" />}
        </button>
        <button
          type="button"
          onClick={() => void getCurrentWindow().close().catch(() => {})}
          aria-label="Close"
          className="flex h-7 w-7 items-center justify-center rounded-full text-zinc-300 transition-colors hover:bg-rose-500/80 hover:text-white"
        >
          <X className="h-3.5 w-3.5" />
        </button>
      </div>
    </header>
  );
}

export function LeftCornerNav({
  activeView,
  onSelectView,
  isProcessing,
  segmentCount,
  clipsCount,
  storageCount,
  customCount,
  errorCount,
}: NavCountsProps) {
  return (
    <aside
      aria-label="Primary Navigation"
      className="fixed left-4 top-20 bottom-6 z-30 flex w-[228px] flex-col justify-between overflow-y-auto rounded-3xl glass-panel p-3 shadow-glass"
    >
      <nav className="flex flex-col gap-1.5">
        {NAV_TABS.map((tab) => {
          const Icon = tab.icon;
          const active = activeView === tab.id;
          const badge = getTabBadge(tab.id, {
            isProcessing,
            segmentCount,
            clipsCount,
            storageCount,
            customCount,
            errorCount,
          });

          return (
            <button
              key={tab.id}
              type="button"
              onClick={() => onSelectView(tab.id)}
              title={`${tab.label} (Ctrl+${tab.shortcut})`}
              className={`relative flex w-full items-center justify-between gap-3 rounded-2xl px-4 py-3 text-[15px] font-medium transition-colors ${
                active ? "text-[#F5F5FA]" : "text-zinc-300 hover:bg-white/[0.04] hover:text-[#F5F5FA]"
              }`}
            >
              {active && (
                <motion.span
                  layoutId="studio-left-nav-pill"
                  transition={{ type: "spring", stiffness: 420, damping: 34 }}
                  className="absolute inset-0 rounded-2xl bg-white/[0.11] border border-white/[0.15] shadow-[inset_0_1px_0_rgba(255,255,255,0.2)]"
                />
              )}
              <span className="relative z-10 flex items-center gap-3 min-w-0">
                <Icon
                  className={`h-[18px] w-[18px] shrink-0 ${
                    active ? "text-cyan-300" : "text-zinc-300"
                  }`}
                />
                <span className="truncate">{tab.label}</span>
              </span>
              {badge && (
                <span
                  className={`relative z-10 rounded-full px-2 py-0.5 tabular-nums text-[11px] font-semibold ${
                    tab.id === "logs" && errorCount > 0
                      ? "bg-rose-500/20 text-rose-300"
                      : tab.id === "input" && isProcessing
                        ? "bg-cyan-400/20 text-cyan-300"
                        : "bg-white/[0.09] text-zinc-200"
                  }`}
                >
                  {badge}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      <div className="mt-4 flex items-center justify-between border-t border-white/[0.06] px-3 pt-3 text-[11px] font-medium tabular-nums text-zinc-400">
        <span>Q / E to switch</span>
        <span>Ctrl+1–6</span>
      </div>
    </aside>
  );
}
