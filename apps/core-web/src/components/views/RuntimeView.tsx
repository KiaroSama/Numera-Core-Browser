"use client";

import { Play, RefreshCw } from "lucide-react";
import { useApp } from "@/lib/store";
import { cn } from "@/lib/utils";
import { DeviceSimCard } from "./DeviceSimCard";
import { ProfilesSection } from "./ProfilesSection";

export function RuntimeView() {
  const { state, launchEngine, checkUpdates, switchView } = useApp();

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-lg font-semibold text-ink">Runtime & Profiles</h1>
          <p className="mt-0.5 text-xs text-ink-secondary">
            Choose a device preset and launch Numera Chromium or Numera Firefox.
          </p>
        </div>
        <span
          className={cn(
            "inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] font-medium",
            state.daemon_connected
              ? "border-ok/35 bg-ok-dim text-ok"
              : "border-line bg-elev text-ink-secondary",
          )}
        >
          <span
            className={cn(
              "h-1.5 w-1.5 rounded-full",
              state.daemon_connected ? "bg-ok" : "bg-ink-muted",
            )}
          />
          {state.daemon_connected ? "Connected" : "Standalone"}
        </span>
      </div>

      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        {state.engines.map((eng) => {
          const icon =
            eng.family === "chromium" ? "/icons/numera-chromium.svg" : "/icons/numera-firefox.svg";
          return (
            <article
              key={eng.family}
              className="flex flex-col gap-4 rounded-xl border border-line bg-panel p-5"
            >
              <div className="flex items-start justify-between gap-3">
                <div className="flex items-center gap-3">
                  <img
                    src={icon}
                    alt={`${eng.display_name} icon`}
                    width={40}
                    height={40}
                    className="h-10 w-10 shrink-0 rounded-lg"
                  />
                  <div>
                    <h2 className="text-[15px] font-semibold text-ink">{eng.display_name}</h2>
                    <p className="text-xs text-ink-secondary">
                      v{eng.version} · {eng.patch_count} engine patches · {eng.launch_mode_label}
                    </p>
                  </div>
                </div>
                <span
                  className={cn(
                    "shrink-0 rounded-full px-2.5 py-0.5 text-[11px] font-medium",
                    eng.installed ? "bg-ok-dim text-ok" : "bg-warn-dim text-warn",
                  )}
                >
                  {eng.installed ? "Installed" : "Not installed"}
                </span>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={() => launchEngine(eng.family)}
                  className="inline-flex h-9 cursor-pointer items-center gap-2 rounded-lg bg-accent px-4 text-xs font-medium text-white transition-colors hover:bg-accent-hover"
                >
                  <Play className="h-3.5 w-3.5" />
                  <span>Launch {eng.display_name}</span>
                </button>
                <button
                  type="button"
                  onClick={() => {
                    checkUpdates();
                    switchView("updates");
                  }}
                  className="inline-flex h-9 cursor-pointer items-center gap-1.5 rounded-lg border border-line bg-card px-3 text-xs font-medium text-ink transition-colors hover:bg-hover"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                  <span>Check updates</span>
                </button>
              </div>
            </article>
          );
        })}
      </div>

      <DeviceSimCard />
      <ProfilesSection />
    </div>
  );
}
