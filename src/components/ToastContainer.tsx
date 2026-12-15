import { AnimatePresence, motion } from "framer-motion";
import { AlertTriangle, CheckCircle2, Info, X, XCircle } from "lucide-react";
import type { ToastItem } from "../types";

interface ToastContainerProps {
  toasts: ToastItem[];
  onDismiss: (id: string) => void;
}

export function ToastContainer({ toasts, onDismiss }: ToastContainerProps) {
  return (
    <AnimatePresence mode="popLayout">
      {toasts.map((toast) => {
          const Icon =
            toast.variant === "success"
              ? CheckCircle2
              : toast.variant === "error"
                ? XCircle
                : toast.variant === "warning"
                  ? AlertTriangle
                  : Info;

          const iconColor =
            toast.variant === "success"
              ? "text-emerald-400"
              : toast.variant === "error"
                ? "text-rose-400"
                : toast.variant === "warning"
                  ? "text-amber-400"
                  : "text-cyan-300";

          return (
            <motion.div
              key={toast.id}
              layout
              initial={{ opacity: 0, x: 24, scale: 0.96 }}
              animate={{ opacity: 1, x: 0, scale: 1 }}
              exit={{ opacity: 0, x: 24, scale: 0.95 }}
              transition={{ duration: 0.2 }}
              className="pointer-events-auto relative overflow-hidden rounded-3xl glass-capsule px-4 py-3 shadow-glass"
            >
              <div className="flex items-start gap-2.5">
                <Icon className={`mt-0.5 h-4 w-4 shrink-0 ${iconColor}`} />
                <div className="min-w-0 flex-1">
                  <p className="text-xs font-semibold text-[#F5F5FA]">{toast.title}</p>
                  {toast.description && (
                    <p className="mt-0.5 text-[11px] text-[#A1A1B5] line-clamp-2">{toast.description}</p>
                  )}
                </div>
                <button
                  type="button"
                  onClick={() => onDismiss(toast.id)}
                  className="rounded-full p-1 text-zinc-400 transition-colors hover:bg-white/[0.08] hover:text-[#F5F5FA]"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
              <motion.div
                initial={{ scaleX: 1 }}
                animate={{ scaleX: 0 }}
                transition={{ duration: toast.durationMs / 1000, ease: "linear" }}
                style={{ transformOrigin: "left" }}
                className="absolute bottom-0 left-3 right-3 h-[2px] rounded-full studio-accent-pill"
              />
            </motion.div>
        );
      })}
    </AnimatePresence>
  );
}
