"use client";

import { ExternalLink, RefreshCw, ShieldCheck } from "lucide-react";
import { useApp } from "@/lib/store";
import { cn } from "@/lib/utils";

export function UpdatesView() {
  const { state, checkUpdates, openExternalUrl } = useApp();

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-lg font-semibold text-ink">Engines & Updates</h1>
          <p className="mt-0.5 text-xs text-ink-secondary">
            Signed TUF metadata verifies every app and browser engine package.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <span className="inline-flex items-center gap-1.5 rounded-full border border-ok/35 bg-ok-dim px-2.5 py-1 text-[11px] font-medium text-ok">
            <ShieldCheck className="h-3.5 w-3.5" />
            <span>TUF {state.tuf_spec_version}</span>
          </span>
          <button
            type="button"
            onClick={checkUpdates}
            className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg bg-accent px-3 text-xs font-medium text-white hover:bg-accent-hover"
          >
            <RefreshCw className="h-3.5 w-3.5" />
            <span>Check updates</span>
          </button>
        </div>
      </div>

      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        {state.updates.length === 0
          ? state.engines.map((eng) => (
              <article key={eng.family} className="rounded-xl border border-line bg-panel p-5">
                <div className="flex items-center justify-between gap-3">
                  <div className="flex items-center gap-3">
                    <img
                      src={
                        eng.family === "chromium"
                          ? "/icons/numera-chromium.svg"
                          : "/icons/numera-firefox.svg"
                      }
                      alt={`${eng.display_name} icon`}
                      width={36}
                      height={36}
                      className="h-9 w-9 rounded-lg"
                    />
                    <div>
                      <h2 className="text-sm font-semibold text-ink">{eng.display_name}</h2>
                      <p className="text-xs text-ink-secondary">Installed v{eng.version}</p>
                    </div>
                  </div>
                  <span
                    className={cn(
                      "rounded-full px-2.5 py-0.5 text-[11px] font-medium",
                      eng.installed ? "bg-ok-dim text-ok" : "bg-warn-dim text-warn",
                    )}
                  >
                    {eng.installed ? "Installed" : "Not installed"}
                  </span>
                </div>
              </article>
            ))
          : state.updates.map((item) => {
              const engineIcon =
                item.component === "chromium"
                  ? "/icons/numera-chromium.svg"
                  : item.component === "firefox"
                    ? "/icons/numera-firefox.svg"
                    : "/icons/logo.svg";
              return (
                <article
                  key={item.component}
                  className="rounded-xl border border-line bg-panel p-5"
                >
                  <div className="flex items-center justify-between gap-3">
                    <div className="flex items-center gap-3">
                      <img
                        src={engineIcon}
                        alt={`${item.display_name} icon`}
                        width={36}
                        height={36}
                        className="h-9 w-9 shrink-0 rounded-lg"
                      />
                      <div>
                        <h2 className="text-sm font-semibold text-ink">{item.display_name}</h2>
                        <p className="mt-0.5 text-xs text-ink-secondary">
                          Current v{item.current_version}
                          {item.available_version ? ` · Available v${item.available_version}` : ""}
                        </p>
                      </div>
                    </div>
                    <span
                      className={cn(
                        "rounded-full px-2.5 py-0.5 text-[11px] font-medium",
                        item.installed ? "bg-ok-dim text-ok" : "bg-warn-dim text-warn",
                      )}
                    >
                      {item.installed ? "Installed" : "Not installed"}
                    </span>
                  </div>
                  <p className="mt-2 text-xs text-ink-muted">{item.status}</p>
                </article>
              );
            })}
      </div>

      <section className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-line bg-panel p-4">
        <div>
          <h3 className="text-sm font-semibold text-ink">Standalone engine archives</h3>
          <p className="text-xs text-ink-secondary">
            Download signed Windows x64 and Linux x64 builds of Numera Chromium and Numera Firefox
            directly from GitHub Releases.
          </p>
        </div>
        <button
          type="button"
          onClick={() => openExternalUrl(state.support.releases_url)}
          className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-line bg-card px-3 text-xs font-medium text-ink hover:bg-hover"
        >
          <span>Open Releases</span>
          <ExternalLink className="h-3.5 w-3.5" />
        </button>
      </section>
    </div>
  );
}
