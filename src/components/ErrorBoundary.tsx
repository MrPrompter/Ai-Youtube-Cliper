import { Component, type ErrorInfo, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AlertTriangle, RotateCcw } from "lucide-react";

interface Props {
  children: ReactNode;
}

interface State {
  hasError: boolean;
  errorMessage: string;
  errorStack: string;
}

export class ErrorBoundary extends Component<Props, State> {
  public state: State = {
    hasError: false,
    errorMessage: "",
    errorStack: "",
  };

  public static getDerivedStateFromError(error: Error): State {
    return {
      hasError: true,
      errorMessage: error.message || "Unexpected rendering error",
      errorStack: error.stack || "",
    };
  }

  public componentDidCatch(error: Error, info: ErrorInfo) {
    const stack = [error.stack, info.componentStack].filter(Boolean).join("\n");
    if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
      void invoke("report_frontend_error", {
        source: "ReactErrorBoundary",
        message: error.message || String(error),
        stack,
      }).catch(() => {});
    }
  }

  private handleReset = () => {
    this.setState({ hasError: false, errorMessage: "", errorStack: "" });
  };

  public render() {
    if (this.state.hasError) {
      return (
        <div className="flex h-screen w-screen items-center justify-center rounded-2xl border border-white/[0.06] bg-[#07070B] p-6 text-[#F5F5FA]">
          <div className="w-full max-w-lg rounded-3xl glass-panel p-6 shadow-glass">
            <div className="flex items-center gap-3 text-rose-300">
              <AlertTriangle className="h-5 w-5 shrink-0" />
              <h2 className="text-base font-semibold">Studio Recovered From a UI Error</h2>
            </div>
            <p className="mt-2 text-xs text-[#A1A1B5]">{this.state.errorMessage}</p>
            {this.state.errorStack && (
              <pre className="mt-3 max-h-40 overflow-auto rounded-2xl border border-white/[0.08] bg-black/40 p-3 font-mono text-[10px] text-[#A1A1B5]">
                {this.state.errorStack}
              </pre>
            )}
            <p className="mt-3 font-mono text-[10px] text-zinc-400">
              Details were logged to crash.log and Activity &amp; Logs.
            </p>
            <div className="mt-4 flex gap-2">
              <button
                type="button"
                onClick={this.handleReset}
                className="inline-flex items-center gap-1.5 rounded-full studio-accent-pill px-4 py-2 text-xs font-semibold text-white"
              >
                <RotateCcw className="h-3.5 w-3.5" />
                <span>Reload Studio</span>
              </button>
            </div>
          </div>
        </div>
      );
    }

    return this.props.children;
  }
}
