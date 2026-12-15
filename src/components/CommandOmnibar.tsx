import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import {
  ArrowRight,
  Check,
  ChevronDown,
  FileAudio,
  FileVideo,
  Globe,
  Loader2,
  Plus,
  Square,
  X,
} from "lucide-react";
import {
  LANGUAGE_MODES,
  WHISPER_MODELS,
  formatSeconds,
  type LanguageMode,
  type LocalMediaMeta,
  type WhisperModelId,
} from "../types";

interface CommandOmnibarProps {
  urlInput: string;
  onChangeUrlInput: (val: string) => void;
  onBrowseFile: (filter: "audio" | "video") => void;
  onClearMedia: () => void;
  localMedia: LocalMediaMeta | null;
  isDraggingFile: boolean;
  selectedModel: WhisperModelId;
  onSelectModel: (model: WhisperModelId) => void;
  selectedLanguage: LanguageMode;
  onSelectLanguage: (lang: LanguageMode) => void;
  isProcessing: boolean;
  onSubmit: () => void;
  onStop: () => void;
}

const SHORT_MODEL_LABELS: Record<WhisperModelId, string> = {
  "large-v3-turbo": "Large-v3 Turbo",
  "large-v3": "Large-v3",
  small: "Small",
};

export function CommandOmnibar({
  urlInput,
  onChangeUrlInput,
  onBrowseFile,
  onClearMedia,
  localMedia,
  isDraggingFile,
  selectedModel,
  onSelectModel,
  selectedLanguage,
  onSelectLanguage,
  isProcessing,
  onSubmit,
  onStop,
}: CommandOmnibarProps) {
  const [focused, setFocused] = useState(false);
  const [uploadOpen, setUploadOpen] = useState(false);
  const [modelOpen, setModelOpen] = useState(false);
  const [langOpen, setLangOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  useEffect(() => {
    const handleClickOutside = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setUploadOpen(false);
        setModelOpen(false);
        setLangOpen(false);
      }
    };
    document.addEventListener("mousedown", handleClickOutside);
    return () => document.removeEventListener("mousedown", handleClickOutside);
  }, []);

  const currentLangOption =
    LANGUAGE_MODES.find((l) => l.id === selectedLanguage) ?? LANGUAGE_MODES[0];

  const canSubmit = !isProcessing && (urlInput.trim().length > 0 || localMedia !== null);

  return (
    <div ref={containerRef} className="relative w-full max-w-2xl">
      {/* Subtle Spotlight Glow Behind Capsule (static radial, zero blur-xl compositing) */}
      <div
        className={`pointer-events-none absolute -inset-2 rounded-[38px] transition-opacity duration-300 ${
          isDraggingFile
            ? "opacity-90 bg-[radial-gradient(ellipse_at_center,rgba(6,182,212,0.22)_0%,rgba(99,102,241,0.14)_45%,transparent_75%)]"
            : focused
              ? "opacity-75 bg-[radial-gradient(ellipse_at_center,rgba(99,102,241,0.2)_0%,rgba(236,72,153,0.12)_50%,transparent_75%)]"
              : "opacity-35 bg-[radial-gradient(ellipse_at_center,rgba(99,102,241,0.12)_0%,transparent_75%)]"
        }`}
      />

      {/* Unified Glass Capsule */}
      <div
        className={`relative flex flex-col rounded-[32px] glass-capsule transition-all duration-200 ${
          isDraggingFile
            ? "border-cyan-400/60 shadow-omnibar-focus"
            : focused
              ? "border-white/25 shadow-omnibar-focus"
              : "border-white/[0.12] shadow-omnibar"
        }`}
      >
        {/* Attached Local Media Chip Row */}
        <AnimatePresence>
          {localMedia && (
            <motion.div
              initial={{ opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: "auto" }}
              exit={{ opacity: 0, height: 0 }}
              className="overflow-hidden px-3.5 pt-3"
            >
              <div className="inline-flex max-w-full items-center gap-2 rounded-full border border-white/[0.12] bg-white/[0.06] py-1 pl-2.5 pr-1.5 text-xs">
                {localMedia.is_video ? (
                  <FileVideo className="h-3.5 w-3.5 shrink-0 text-pink-400" />
                ) : (
                  <FileAudio className="h-3.5 w-3.5 shrink-0 text-cyan-400" />
                )}
                <span className="truncate font-medium text-[#F5F5FA] max-w-[260px]">
                  {localMedia.file_name}
                </span>
                <span className="shrink-0 rounded-full bg-white/[0.08] px-2 py-0.5 font-mono text-[10px] text-[#A1A1B5]">
                  {localMedia.size_formatted}
                  {localMedia.duration > 0 ? ` • ${formatSeconds(localMedia.duration)}` : ""}
                </span>
                <button
                  type="button"
                  onClick={onClearMedia}
                  disabled={isProcessing}
                  aria-label="Remove attached file"
                  className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-[#A1A1B5] transition-colors hover:bg-white/[0.14] hover:text-white disabled:opacity-40"
                >
                  <X className="h-3 w-3" />
                </button>
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        {/* Main Capsule Row */}
        <div className="flex items-center gap-2 p-2">
          {/* Left: Choose Audio or Video + Button */}
          <button
            type="button"
            disabled={isProcessing}
            onClick={() => {
              setModelOpen(false);
              setLangOpen(false);
              setUploadOpen((o) => !o);
            }}
            title="Upload Audio or Video file"
            aria-label="Upload Audio or Video file"
            className="flex h-10 w-10 shrink-0 items-center justify-center rounded-full border border-white/[0.1] bg-white/[0.06] text-[#A1A1B5] transition-all hover:border-white/25 hover:bg-white/[0.12] hover:text-white disabled:opacity-45"
          >
            <Plus className="h-4 w-4" />
          </button>

          {/* Center: Borderless Auto-Focus Input */}
          <input
            ref={inputRef}
            type="text"
            value={localMedia ? "" : urlInput}
            disabled={isProcessing}
            onFocus={() => setFocused(true)}
            onBlur={() => setFocused(false)}
            onChange={(e) => onChangeUrlInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && canSubmit) {
                onSubmit();
              }
            }}
            placeholder={
              isDraggingFile
                ? "Drop your audio or video file to attach..."
                : localMedia
                  ? "Ready to transcribe attached file — or paste a YouTube link..."
                  : "Paste YouTube link or drop audio/video..."
            }
            className="min-w-0 flex-1 bg-transparent px-1.5 text-sm text-[#F5F5FA] placeholder:text-zinc-400 focus:outline-none disabled:opacity-60"
          />

          {/* Clear Link Button */}
          {!localMedia && urlInput.length > 0 && !isProcessing && (
            <button
              type="button"
              onClick={onClearMedia}
              aria-label="Clear input"
              className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-zinc-400 transition-colors hover:bg-white/[0.08] hover:text-[#F5F5FA]"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}

          {/* Right 1: Compact Language Selector Pill */}
          <button
            type="button"
            disabled={isProcessing}
            onClick={() => {
              setUploadOpen(false);
              setModelOpen(false);
              setLangOpen((o) => !o);
            }}
            title={`Language: ${currentLangOption.label}`}
            className="flex h-9 shrink-0 items-center gap-1.5 rounded-full border border-white/[0.1] bg-white/[0.05] px-3 text-xs font-medium text-zinc-300 transition-colors hover:border-white/25 hover:bg-white/[0.1] hover:text-[#F5F5FA] disabled:opacity-50"
          >
            <Globe className="h-3.5 w-3.5 opacity-80" />
            <span className="hidden sm:inline">{currentLangOption.shortLabel}</span>
            <ChevronDown className="h-3 w-3 opacity-70" />
          </button>

          {/* Right 2: Compact Model Selector Pill */}
          <button
            type="button"
            disabled={isProcessing}
            onClick={() => {
              setUploadOpen(false);
              setLangOpen(false);
              setModelOpen((o) => !o);
            }}
            className="flex h-9 shrink-0 items-center gap-1.5 rounded-full border border-white/[0.1] bg-white/[0.05] px-3 text-xs font-medium text-zinc-300 transition-colors hover:border-white/25 hover:bg-white/[0.1] hover:text-[#F5F5FA] disabled:opacity-50"
          >
            <span className="hidden sm:inline">{SHORT_MODEL_LABELS[selectedModel]}</span>
            <span className="sm:hidden font-mono text-[11px]">Model</span>
            <ChevronDown className="h-3.5 w-3.5 opacity-70" />
          </button>

          {/* Right 2: Submit / Stop Action Pill */}
          {isProcessing ? (
            <motion.button
              type="button"
              whileHover={{ scale: 1.03 }}
              whileTap={{ scale: 0.96 }}
              onClick={onStop}
              title="Stop transcription and free GPU VRAM"
              className="flex h-10 shrink-0 items-center gap-1.5 rounded-full bg-rose-500/90 px-4 text-xs font-semibold text-white shadow-[0_0_24px_-4px_rgba(244,63,94,0.75)] transition-colors hover:bg-rose-500"
            >
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
              <Square className="h-3 w-3 fill-current" />
            </motion.button>
          ) : (
            <motion.button
              type="button"
              disabled={!canSubmit}
              whileHover={canSubmit ? { scale: 1.04 } : undefined}
              whileTap={canSubmit ? { scale: 0.96 } : undefined}
              onClick={onSubmit}
              title="Start transcription (Enter)"
              className={`flex h-10 w-10 shrink-0 items-center justify-center rounded-full transition-all ${
                canSubmit
                  ? "studio-accent-pill text-white shadow-[0_0_26px_-4px_rgba(236,72,153,0.7)] hover:brightness-110"
                  : "bg-white/[0.07] text-zinc-400 cursor-not-allowed"
              }`}
            >
              <ArrowRight className="h-4 w-4" />
            </motion.button>
          )}
        </div>
      </div>

      {/* Left Popover: Choose Audio or Video */}
      <AnimatePresence>
        {uploadOpen && (
          <motion.div
            initial={{ opacity: 0, y: 8, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 6, scale: 0.97 }}
            transition={{ duration: 0.16 }}
            className="absolute left-0 top-full z-40 mt-2.5 w-56 rounded-3xl glass-capsule p-2 shadow-glass"
          >
            <div className="space-y-1">
              <button
                type="button"
                onClick={() => {
                  setUploadOpen(false);
                  onBrowseFile("audio");
                }}
                className="flex w-full items-center gap-2.5 rounded-2xl px-3 py-2.5 text-left text-xs font-semibold text-[#F5F5FA] transition-colors hover:bg-white/[0.08]"
              >
                <FileAudio className="h-4 w-4 shrink-0 text-cyan-300" />
                <span>Upload Audio</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  setUploadOpen(false);
                  onBrowseFile("video");
                }}
                className="flex w-full items-center gap-2.5 rounded-2xl px-3 py-2.5 text-left text-xs font-semibold text-[#F5F5FA] transition-colors hover:bg-white/[0.08]"
              >
                <FileVideo className="h-4 w-4 shrink-0 text-pink-300" />
                <span>Upload Video</span>
              </button>
            </div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* Right Popover: Language Selector */}
      <AnimatePresence>
        {langOpen && (
          <motion.div
            initial={{ opacity: 0, y: 8, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 6, scale: 0.97 }}
            transition={{ duration: 0.16 }}
            className="absolute right-24 top-full z-40 mt-2.5 w-64 rounded-3xl glass-capsule p-2 shadow-glass"
          >
            <div className="px-3 py-1.5 font-mono text-[10px] uppercase tracking-[0.16em] text-[#B4B4C4]">
              Speech Language
            </div>
            <div className="space-y-1">
              {LANGUAGE_MODES.map((lang) => {
                const active = selectedLanguage === lang.id;
                return (
                  <button
                    key={lang.id}
                    type="button"
                    onClick={() => {
                      onSelectLanguage(lang.id);
                      setLangOpen(false);
                    }}
                    className={`flex w-full items-start justify-between gap-2 rounded-2xl px-3 py-2 text-left transition-colors ${
                      active ? "bg-white/[0.11]" : "hover:bg-white/[0.06]"
                    }`}
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <span className="text-xs font-semibold text-[#F5F5FA]">{lang.label}</span>
                        {lang.badge && (
                          <span className="rounded-full border border-cyan-400/30 bg-cyan-400/10 px-1.5 py-0.5 font-mono text-[9px] font-medium text-cyan-200">
                            {lang.badge}
                          </span>
                        )}
                        {active && <Check className="h-3.5 w-3.5 shrink-0 text-white" />}
                      </div>
                      <p className="mt-0.5 text-[11px] text-zinc-300">{lang.hint}</p>
                    </div>
                  </button>
                );
              })}
            </div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* Right Popover: High-VRAM Flagship Whisper Models Only */}
      <AnimatePresence>
        {modelOpen && (
          <motion.div
            initial={{ opacity: 0, y: 8, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 6, scale: 0.97 }}
            transition={{ duration: 0.16 }}
            className="absolute right-0 top-full z-40 mt-2.5 w-[22rem] rounded-3xl glass-capsule p-2 shadow-glass"
          >
            <div className="px-3 py-1.5 font-mono text-[10px] uppercase tracking-[0.16em] text-[#B4B4C4]">
              Whisper Engine
            </div>
            <div className="space-y-1">
              {WHISPER_MODELS.map((m) => {
                const active = selectedModel === m.id;
                return (
                  <button
                    key={m.id}
                    type="button"
                    onClick={() => {
                      onSelectModel(m.id);
                      setModelOpen(false);
                    }}
                    className={`flex w-full items-start justify-between gap-3 rounded-2xl px-3 py-2.5 text-left transition-colors ${
                      active ? "bg-white/[0.11]" : "hover:bg-white/[0.06]"
                    }`}
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <span className="text-xs font-semibold text-[#F5F5FA]">{m.label}</span>
                        {active && <Check className="h-3.5 w-3.5 shrink-0 text-cyan-300" />}
                      </div>
                      <p className="mt-0.5 text-[11px] leading-relaxed text-zinc-300">
                        {m.description}
                      </p>
                    </div>
                    <span className="shrink-0 rounded-full border border-white/[0.1] bg-white/[0.05] px-2.5 py-0.5 font-mono text-[10px] text-cyan-300">
                      {m.vram}
                    </span>
                  </button>
                );
              })}
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
