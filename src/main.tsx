import React from "react";
import ReactDOM from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import App from "./App";
import { ErrorBoundary } from "./components/ErrorBoundary";
import "./index.css";

function forwardCrashToBackend(source: string, message: string, stack?: string) {
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    void invoke("report_frontend_error", {
      source,
      message,
      stack: stack ?? null,
    }).catch(() => {});
  }
}

window.addEventListener("error", (event) => {
  const err = event.error as Error | undefined;
  forwardCrashToBackend(
    "window.onerror",
    event.message || err?.message || "Uncaught error",
    err?.stack || `${event.filename}:${event.lineno}:${event.colno}`
  );
});

window.addEventListener("unhandledrejection", (event) => {
  const reason = event.reason as Error | string | undefined;
  const message =
    typeof reason === "string"
      ? reason
      : reason?.message || "Unhandled promise rejection";
  const stack = typeof reason === "object" && reason ? reason.stack : undefined;
  forwardCrashToBackend("unhandledrejection", message, stack);
});

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </React.StrictMode>
);
