"use client";

import { useState } from "react";
import { Check, Copy, RefreshCw } from "lucide-react";
import { useApp } from "@/lib/store";
import { cn } from "@/lib/utils";

export function DiagnosticsView() {
  const { state, refreshDiagnostics, pushToast } = useApp();
  const [copied, setCopied] = useState(false);
  const d = state.diagnostics;

  const copySummary = async () => {
    try {
      await navigator.clipboard.writeText(JSON.stringify(d, null, 2));
      setCopied(true);
      pushToast("Diagnostic summary copied.");
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      pushToast("Clipboard access unavailable.", "error");
    }
  };

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-lg font-semibold text-ink">Diagnostics</h1>
          <p className="mt-0.5 text-xs text-ink-secondary">
            Host platform, daemon readiness, engine paths, and parity surfaces.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => void copySummary()}
            className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-line bg-card px-3 text-xs font-medium text-ink hover:bg-hover"
          >
            {copied ? <Check className="h-3.5 w-3.5 text-ok" /> : <Copy className="h-3.5 w-3.5" />}
            <span>{copied ? "Copied" : "Copy summary"}</span>
          </button>
          <button
            type="button"
            onClick={refreshDiagnostics}
            className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg bg-accent px-3 text-xs font-medium text-white hover:bg-accent-hover"
          >
            <RefreshCw className="h-3.5 w-3.5" />
            <span>Refresh</span>
          </button>
        </div>
      </div>

      <section className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <div className="rounded-xl border border-line bg-panel p-4">
          <div className="text-[11px] font-medium text-ink-muted">Readiness</div>
          <div
            className={cn(
              "mt-1 inline-flex items-center gap-1.5 text-sm font-semibold",
              d.readiness.toLowerCase() === "ready" ? "text-ok" : "text-warn",
            )}
          >
            <span
              className={cn(
                "h-2 w-2 rounded-full",
                d.readiness.toLowerCase() === "ready" ? "bg-ok" : "bg-warn",
              )}
            />
            {d.readiness}
          </div>
        </div>
        <div className="rounded-xl border border-line bg-panel p-4">
          <div className="text-[11px] font-medium text-ink-muted">Platform</div>
          <div className="mt-1 text-sm font-semibold text-ink">
            {d.host_platform_display} (JS: {d.js_platform})
          </div>
        </div>
        <div className="rounded-xl border border-line bg-panel p-4">
          <div className="text-[11px] font-medium text-ink-muted">MCP Server</div>
          <div className="mt-1 text-sm font-semibold tabular-nums text-ink">
            {d.mcp_tool_count} tools
          </div>
        </div>
        <div className="rounded-xl border border-line bg-panel p-4">
          <div className="text-[11px] font-medium text-ink-muted">Daemon</div>
          <div
            className={cn(
              "mt-1 text-sm font-semibold",
              d.daemon_connected ? "text-ok" : "text-ink-secondary",
            )}
          >
            {d.daemon_connected ? "Connected" : "Standalone"}
          </div>
        </div>
      </section>

      <section className="rounded-xl border border-line bg-panel p-5">
        <h2 className="text-sm font-semibold text-ink">Engine binaries</h2>
        <dl className="mt-3 space-y-2 text-xs">
          <div className="flex flex-wrap justify-between gap-2 rounded-lg bg-elev px-3 py-2">
            <dt className="font-medium text-ink-secondary">Numera Chromium</dt>
            <dd className="font-mono text-ink break-all">{d.chromium_path ?? "Not located"}</dd>
          </div>
          <div className="flex flex-wrap justify-between gap-2 rounded-lg bg-elev px-3 py-2">
            <dt className="font-medium text-ink-secondary">Numera Firefox</dt>
            <dd className="font-mono text-ink break-all">{d.firefox_path ?? "Not located"}</dd>
          </div>
        </dl>
      </section>

      {d.parity_surfaces.length > 0 && (
        <section className="rounded-xl border border-line bg-panel p-5">
          <h2 className="mb-3 text-sm font-semibold text-ink">Parity surfaces</h2>
          <div className="flex flex-wrap gap-2">
            {d.parity_surfaces.map((surface) => (
              <span
                key={surface}
                className="rounded-full border border-line bg-elev px-2.5 py-1 text-[11px] font-medium text-ink-row"
              >
                {surface}
              </span>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
