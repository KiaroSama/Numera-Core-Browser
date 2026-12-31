"use client";

import { CheckCircle2, AlertTriangle, X } from "lucide-react";
import { useApp } from "@/lib/store";
import { cn } from "@/lib/utils";

export function Toaster() {
  const { toasts, dismissToast } = useApp();
  if (toasts.length === 0) {
    return null;
  }

  return (
    <div aria-live="polite" className="fixed bottom-4 right-4 z-50 flex max-w-sm flex-col gap-2">
      {toasts.map((toast) => (
        <div
          key={toast.id}
          className={cn(
            "flex items-start gap-2.5 rounded-lg border px-3 py-2.5 text-xs shadow-[var(--menu-shadow)]",
            toast.tone === "error"
              ? "border-danger/40 bg-panel text-danger"
              : toast.tone === "warn"
                ? "border-warn/40 bg-panel text-warn"
                : "border-ok/40 bg-panel text-ink",
          )}
        >
          {toast.tone === "ok" ? (
            <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok" />
          ) : (
            <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
          )}
          <span className="flex-1 leading-relaxed">{toast.message}</span>
          <button
            type="button"
            aria-label="Dismiss notification"
            onClick={() => dismissToast(toast.id)}
            className="cursor-pointer rounded p-0.5 text-ink-muted hover:text-ink"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      ))}
    </div>
  );
}
