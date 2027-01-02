"use client";

import { useRef } from "react";
import { ChevronRight, Minus, Moon, PanelLeft, Search, Square, Sun, X } from "lucide-react";
import { desktopApi, isTauriRuntime } from "@/lib/tauri";
import { useApp } from "@/lib/store";
import type { UiView } from "@/lib/types";
import { Hint } from "./Tooltip";

const VIEW_LABELS: Record<UiView, string> = {
  runtime: "Runtime & Profiles",
  updates: "Engines & Updates",
  cache: "Storage & Cache",
  diagnostics: "Diagnostics",
  donate: "Support & Donate",
};

function handleSmoothClose(pending: { current: boolean }, onError: () => void): void {
  if (!isTauriRuntime() || pending.current) {
    return;
  }
  pending.current = true;
  const style = document.body.style;
  const opacity = style.getPropertyValue("opacity");
  const opacityPriority = style.getPropertyPriority("opacity");
  const transition = style.getPropertyValue("transition");
  const transitionPriority = style.getPropertyPriority("transition");
  style.transition = "opacity 180ms cubic-bezier(0.4, 0, 1, 1)";
  style.opacity = "0";
  window.setTimeout(async () => {
    try {
      await desktopApi.windowClose();
    } catch {
      style.setProperty("transition", transition, transitionPriority);
      style.setProperty("opacity", opacity, opacityPriority);
      pending.current = false;
      onError();
    }
  }, 180);
}

export function Titlebar() {
  const {
    state,
    resolvedTheme,
    toggleTheme,
    toggleSidebar,
    setCommandOpen,
    setFontScale,
    pushToast,
  } = useApp();
  const closePending = useRef(false);

  return (
    <header
      data-tauri-drag-region
      className="flex h-[38px] w-full shrink-0 select-none items-center justify-between bg-chrome pl-2 pr-0"
    >
      <div className="flex min-w-[140px] items-center gap-1">
        <Hint label="Toggle sidebar (Ctrl+B)">
          <button
            type="button"
            onClick={toggleSidebar}
            aria-label="Toggle sidebar"
            className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-ink-secondary transition-colors hover:bg-hover hover:text-ink"
          >
            <PanelLeft className="h-4 w-4" strokeWidth={1.65} />
          </button>
        </Hint>
      </div>

      <div
        data-tauri-drag-region
        className="flex min-w-0 items-center gap-1.5 truncate text-[12px] text-ink-secondary"
      >
        <span className="font-medium text-ink-secondary">Numera Core Browser</span>
        <ChevronRight className="h-3.5 w-3.5 shrink-0 text-ink-muted" />
        <span className="truncate font-medium text-ink">{VIEW_LABELS[state.view]}</span>
      </div>

      <div className="flex h-full items-center gap-1">
        <button
          type="button"
          onClick={() => setCommandOpen(true)}
          aria-label="Open command palette"
          className="mr-1 inline-flex h-[24px] cursor-pointer items-center gap-1.5 rounded-md border border-line bg-panel px-2 text-[11px] text-ink-secondary transition-colors hover:bg-hover hover:text-ink"
        >
          <Search className="h-3 w-3" />
          <span className="hidden sm:inline">Ctrl+K</span>
        </button>

        <Hint label={`Text size: ${Math.round(state.font_scale * 100)}% (click to reset)`}>
          <button
            type="button"
            onClick={() => setFontScale(1)}
            aria-label="Reset text size"
            className="inline-flex h-7 cursor-pointer items-center justify-center rounded-md px-1.5 text-[11px] font-medium tabular-nums text-ink-secondary transition-colors hover:bg-hover hover:text-ink"
          >
            {Math.round(state.font_scale * 100)}%
          </button>
        </Hint>

        <Hint label={resolvedTheme === "dark" ? "Switch to light theme" : "Switch to dark theme"}>
          <button
            type="button"
            onClick={toggleTheme}
            aria-label={resolvedTheme === "dark" ? "Switch to light theme" : "Switch to dark theme"}
            className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-ink-secondary transition-colors hover:bg-hover hover:text-ink"
          >
            {resolvedTheme === "dark" ? (
              <Sun className="h-3.5 w-3.5" strokeWidth={1.7} />
            ) : (
              <Moon className="h-3.5 w-3.5" strokeWidth={1.7} />
            )}
          </button>
        </Hint>

        <div className="ml-1 flex h-full items-stretch">
          <Hint label="Minimize">
            <button
              type="button"
              aria-label="Minimize window"
              onClick={() => {
                if (isTauriRuntime()) {
                  void desktopApi.windowMinimize();
                }
              }}
              className="inline-flex h-full w-11 cursor-pointer items-center justify-center text-ink-secondary transition-colors hover:bg-hover hover:text-ink"
            >
              <Minus className="h-3.5 w-3.5" strokeWidth={1.7} />
            </button>
          </Hint>
          <Hint label="Maximize or restore">
            <button
              type="button"
              aria-label="Maximize or restore window"
              onClick={() => {
                if (isTauriRuntime()) {
                  void desktopApi.windowToggleMaximize();
                }
              }}
              className="inline-flex h-full w-11 cursor-pointer items-center justify-center text-ink-secondary transition-colors hover:bg-hover hover:text-ink"
            >
              <Square className="h-3 w-3" strokeWidth={1.7} />
            </button>
          </Hint>
          <Hint label="Close">
            <button
              type="button"
              aria-label="Close window"
              onClick={() =>
                handleSmoothClose(closePending, () =>
                  pushToast("Window could not be closed.", "error"),
                )
              }
              className="inline-flex h-full w-11 cursor-pointer items-center justify-center text-ink-secondary transition-colors hover:bg-[#c42b1c] hover:text-white"
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.8} />
            </button>
          </Hint>
        </div>
      </div>
    </header>
  );
}
