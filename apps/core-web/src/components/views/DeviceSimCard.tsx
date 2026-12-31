"use client";

import { useMemo, useState } from "react";
import { Check, Copy, Info, RotateCw } from "lucide-react";
import { useApp } from "@/lib/store";
import type { OsFamily } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Hint } from "../shell/Tooltip";

const OS_TABS: Array<{ id: OsFamily; label: string }> = [
  { id: "windows", label: "Windows" },
  { id: "macos", label: "macOS" },
  { id: "linux", label: "Linux" },
  { id: "android", label: "Android" },
  { id: "ios", label: "iPhone (iOS)" },
];

export function DeviceSimCard() {
  const { state, selectOsFamily, selectPreset, toggleOrientation, pushToast } = useApp();
  const [copied, setCopied] = useState(false);

  const osPresets = useMemo(
    () => state.presets.filter((p) => p.os_family === state.selected_os),
    [state.presets, state.selected_os],
  );
  const active =
    osPresets.find((p) => p.preset_id === state.selected_preset_id) ??
    osPresets[0] ??
    state.presets[0];

  const isPortrait = active ? (active.is_desktop ? false : state.portrait) : false;
  const vpW = active
    ? isPortrait
      ? Math.min(active.viewport_width, active.viewport_height)
      : Math.max(active.viewport_width, active.viewport_height)
    : 0;
  const vpH = active
    ? isPortrait
      ? Math.max(active.viewport_width, active.viewport_height)
      : Math.min(active.viewport_width, active.viewport_height)
    : 0;

  const rows = useMemo<Array<[string, string]>>(() => {
    if (!active) {
      return [];
    }
    const fp = active.fingerprint;
    return [
      ["Platform", `${fp.navigator_platform} · ${fp.navigator_vendor}`],
      [
        "Client Hints",
        `${fp.ua_ch_platform} ${fp.ua_ch_platform_version}${fp.ua_ch_model ? ` · ${fp.ua_ch_model}` : ""}`,
      ],
      ["WebGL GPU", fp.webgl_renderer],
      ["WebGPU", `${fp.webgpu_vendor} / ${fp.webgpu_architecture} · ${fp.webgpu_description}`],
      [
        "Display",
        `${vpW} × ${vpH} @ ${active.device_pixel_ratio.toFixed(2)}× (${active.is_desktop ? "Maximized" : isPortrait ? "Portrait" : "Landscape"})`,
      ],
      [
        "Input & Touch",
        `${active.max_touch_points} touch · pointer: ${active.pointer} · hover: ${active.hover}`,
      ],
      [
        "System Font",
        `${fp.system_ui_font} · ${fp.color_gamut.toUpperCase()} / ${fp.dynamic_range}`,
      ],
      [
        "Voices & Auth",
        `${fp.speech_voices} · WebAuthn UVPAA: ${fp.webauthn_uvpaa ? "Yes" : "No"}`,
      ],
      [
        "Hardware & EOL",
        `${fp.hardware_concurrency} cores · ${fp.device_memory_gb} GB · ${fp.line_break}`,
      ],
    ];
  }, [active, isPortrait, vpH, vpW]);

  if (!active) {
    return null;
  }

  const fp = active.fingerprint;

  const handleCopyJson = async () => {
    try {
      await navigator.clipboard.writeText(JSON.stringify(active, null, 2));
      setCopied(true);
      pushToast("Fingerprint preset copied.");
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      pushToast("Clipboard access unavailable.", "error");
    }
  };

  return (
    <section className="rounded-xl border border-line bg-panel p-5">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-[15px] font-semibold text-ink">Device & OS Simulation</h2>
          <p className="mt-0.5 text-xs text-ink-secondary">
            Engine-applied navigator, GPU, WebGPU, fonts, media queries, and touch signals.
          </p>
        </div>
        <div className="flex items-center gap-2">
          {active.emulation_note && (
            <Hint label={active.emulation_note}>
              <button
                type="button"
                aria-label="Emulation scope details"
                className="inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-lg border border-line bg-card text-ink-secondary transition-colors hover:bg-hover hover:text-ink"
              >
                <Info className="h-3.5 w-3.5" />
              </button>
            </Hint>
          )}
          <button
            type="button"
            onClick={() => void handleCopyJson()}
            className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-line bg-card px-3 text-xs font-medium text-ink transition-colors hover:bg-hover"
          >
            {copied ? <Check className="h-3.5 w-3.5 text-ok" /> : <Copy className="h-3.5 w-3.5" />}
            <span>{copied ? "Copied" : "Copy JSON"}</span>
          </button>
        </div>
      </div>

      <div
        role="tablist"
        aria-label="Operating system family"
        className="mb-4 flex flex-wrap gap-1.5 border-b border-line-subtle pb-3"
      >
        {OS_TABS.map((tab) => {
          const selected = state.selected_os === tab.id;
          return (
            <button
              key={tab.id}
              role="tab"
              type="button"
              aria-selected={selected}
              onClick={() => selectOsFamily(tab.id)}
              className={cn(
                "cursor-pointer rounded-lg px-3 py-1.5 text-xs font-medium transition-colors",
                selected
                  ? "bg-accent text-white"
                  : "bg-card text-ink-secondary hover:bg-hover hover:text-ink",
              )}
            >
              {tab.label}
            </button>
          );
        })}
      </div>

      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2">
          {osPresets.map((preset) => (
            <button
              key={preset.preset_id}
              type="button"
              onClick={() => selectPreset(preset.preset_id)}
              className={cn(
                "cursor-pointer rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors",
                active.preset_id === preset.preset_id
                  ? "border-accent bg-accent-dim text-ink"
                  : "border-line bg-card text-ink-secondary hover:bg-hover hover:text-ink",
              )}
            >
              {preset.display_name}
            </button>
          ))}
        </div>

        {!active.is_desktop && (
          <button
            type="button"
            role="switch"
            aria-checked={state.portrait}
            onClick={() => toggleOrientation(!state.portrait)}
            className="inline-flex cursor-pointer items-center gap-2.5 text-xs font-medium text-ink-secondary"
          >
            <RotateCw className="h-3.5 w-3.5" />
            <span>{state.portrait ? "Portrait" : "Landscape"}</span>
            <span
              className={cn(
                "relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border transition-colors",
                state.portrait ? "border-accent bg-accent" : "border-control bg-card",
              )}
            >
              <span
                className={cn(
                  "h-3.5 w-3.5 rounded-full bg-white shadow transition-transform duration-150",
                  state.portrait ? "translate-x-[18px]" : "translate-x-[2px]",
                )}
              />
            </span>
          </button>
        )}
      </div>

      <div className="mb-3 rounded-lg border border-line-subtle bg-card px-3 py-2 font-mono text-[11px] leading-relaxed text-ink-row break-all">
        {fp.user_agent}
      </div>

      <dl className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
        {rows.map(([label, val]) => (
          <div key={label} className="rounded-lg border border-line-subtle bg-elev px-3 py-2">
            <dt className="text-[11px] font-medium text-ink-muted">{label}</dt>
            <dd className="mt-0.5 truncate text-xs text-ink" title={val}>
              {val}
            </dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
