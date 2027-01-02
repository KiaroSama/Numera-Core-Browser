"use client";

import { useState } from "react";
import { HardDrive, RefreshCw, Trash2 } from "lucide-react";
import { useApp } from "@/lib/store";
import { formatBytes } from "@/lib/utils";

export function CacheView() {
  const { state, inspectCache, purgeCache } = useApp();
  const [confirmClean, setConfirmClean] = useState(false);

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-lg font-semibold text-ink">Storage & Cache</h1>
          <p className="mt-0.5 text-xs text-ink-secondary">
            Inspect and clean staged packages, stale downloads, and temporary scratch files.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={inspectCache}
            className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-line bg-card px-3 text-xs font-medium text-ink hover:bg-hover"
          >
            <RefreshCw className="h-3.5 w-3.5" />
            <span>Refresh</span>
          </button>
          <button
            type="button"
            onClick={() => purgeCache(true)}
            className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-line bg-card px-3 text-xs font-medium text-ink hover:bg-hover"
          >
            <span>Preview cleanup</span>
          </button>
          <button
            type="button"
            onClick={() => setConfirmClean(true)}
            className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg bg-accent px-3 text-xs font-medium text-white hover:bg-accent-hover"
          >
            <Trash2 className="h-3.5 w-3.5" />
            <span>Clean cache</span>
          </button>
        </div>
      </div>

      <section className="grid grid-cols-1 gap-3 sm:grid-cols-3">
        {!state.cache.inspected || state.cache.categories.length === 0 ? (
          <div className="col-span-full rounded-xl border border-line bg-panel p-6 text-center text-xs text-ink-muted">
            <HardDrive className="mx-auto mb-2 h-5 w-5 text-ink-muted" />
            {state.cache.inspected
              ? "No cached scratch files found."
              : "Cache contents are not currently verified. Refresh to inspect."}
          </div>
        ) : (
          state.cache.categories.map((cat) => (
            <div key={cat.category} className="rounded-xl border border-line bg-panel p-4">
              <div className="text-xs font-medium text-ink-secondary">{cat.label}</div>
              <div className="mt-1.5 text-xl font-semibold tabular-nums text-ink">
                {formatBytes(cat.bytes)}
              </div>
              <div className="mt-1 text-[11px] tabular-nums text-ink-muted">
                {cat.file_count} files
                {cat.skipped_locked_count > 0 ? ` · ${cat.skipped_locked_count} locked` : ""}
              </div>
            </div>
          ))
        )}
      </section>

      <footer className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-line-subtle bg-elev px-4 py-3 text-xs text-ink-secondary">
        <span>
          Total reclaimable:{" "}
          <strong className="tabular-nums text-ink">
            {state.cache.inspected ? formatBytes(state.cache.total_bytes) : "Unknown"}
          </strong>
          {state.cache.inspected && ` (${state.cache.file_count} files)`}
        </span>
        {state.cache.inspected && state.cache.skipped_locked_count > 0 && (
          <span className="tabular-nums text-ink-muted">
            {state.cache.skipped_locked_count} active files protected
          </span>
        )}
      </footer>

      {confirmClean && (
        <div
          role="alertdialog"
          aria-modal="true"
          aria-label="Clean cache confirmation"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4"
        >
          <div className="w-full max-w-sm rounded-xl border border-line bg-panel p-5 shadow-[var(--menu-shadow)]">
            <h3 className="text-sm font-semibold text-ink">Delete cached files?</h3>
            <p className="mt-1.5 text-xs text-ink-secondary">
              {state.cache.inspected
                ? `Removes ${formatBytes(state.cache.total_bytes)} of temporary and stale files.`
                : "The reclaimable amount is unknown. Cleanup removes eligible temporary and stale files."}{" "}
              Active profiles and installed engines stay untouched.
            </p>
            <div className="mt-4 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setConfirmClean(false)}
                className="h-8 cursor-pointer rounded-lg border border-line bg-card px-3 text-xs font-medium text-ink hover:bg-hover"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => {
                  purgeCache(false);
                  setConfirmClean(false);
                }}
                className="h-8 cursor-pointer rounded-lg bg-danger px-3 text-xs font-medium text-white hover:opacity-90"
              >
                Delete cached files
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
