"use client";

import { useState } from "react";
import type { ReactNode } from "react";
import { Command, MonitorCog, Moon, Search, Sun } from "lucide-react";
import { useApp } from "@/lib/store";
import type { UiView } from "@/lib/types";

const ITEMS: Array<{
  id: string;
  label: string;
  group: string;
  run: "view" | "engine" | "theme";
  target?: string;
}> = [
  {
    id: "v-runtime",
    label: "Go to Runtime & Profiles",
    group: "Views",
    run: "view",
    target: "runtime",
  },
  {
    id: "v-updates",
    label: "Go to Engines & Updates",
    group: "Views",
    run: "view",
    target: "updates",
  },
  { id: "v-cache", label: "Go to Storage & Cache", group: "Views", run: "view", target: "cache" },
  { id: "v-diag", label: "Go to Diagnostics", group: "Views", run: "view", target: "diagnostics" },
  {
    id: "v-donate",
    label: "Go to Support & Donate",
    group: "Views",
    run: "view",
    target: "donate",
  },
  {
    id: "e-cr",
    label: "Launch Numera Chromium",
    group: "Engines",
    run: "engine",
    target: "chromium",
  },
  {
    id: "e-ff",
    label: "Launch Numera Firefox",
    group: "Engines",
    run: "engine",
    target: "firefox",
  },
  { id: "t-toggle", label: "Toggle Dark / Light theme", group: "Appearance", run: "theme" },
];

const ITEMS_INDEXED = ITEMS.map((item) => ({
  ...item,
  labelLower: item.label.toLowerCase(),
}));

export function CommandPalette() {
  const { commandOpen, setCommandOpen, switchView, launchEngine, toggleTheme, resolvedTheme } =
    useApp();
  const [query, setQuery] = useState("");

  if (!commandOpen) {
    return null;
  }

  const normalizedQuery = query.trim().toLowerCase();
  const filtered = normalizedQuery
    ? ITEMS_INDEXED.filter((item) => item.labelLower.includes(normalizedQuery))
    : ITEMS_INDEXED;

  const closePalette = () => {
    setCommandOpen(false);
    setQuery("");
  };

  const execute = (item: (typeof ITEMS)[number]) => {
    closePalette();
    if (item.run === "view" && item.target) {
      switchView(item.target as UiView);
    }
    if (item.run === "engine" && item.target) {
      launchEngine(item.target as "chromium" | "firefox");
    }
    if (item.run === "theme") {
      toggleTheme();
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Command palette"
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/50 pt-[14vh]"
      onClick={closePalette}
    >
      <div
        className="w-full max-w-lg overflow-hidden rounded-xl border border-line bg-panel shadow-[var(--menu-shadow)]"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-2 border-b border-line-subtle px-3.5 py-2.5">
          <Search className="h-4 w-4 text-ink-muted" />
          <input
            autoFocus
            aria-label="Search commands"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                closePalette();
              }
              if (e.key === "Enter" && filtered[0]) {
                execute(filtered[0]);
              }
            }}
            placeholder="Search views, engines, or actions"
            className="w-full bg-transparent text-sm text-ink placeholder:text-ink-muted focus:outline-none"
          />
          <button
            type="button"
            aria-label="Close command palette"
            onClick={closePalette}
            className="cursor-pointer rounded border border-line px-1.5 py-0.5 font-mono text-[10px] text-ink-muted hover:bg-hover hover:text-ink"
          >
            Esc
          </button>
        </div>
        <div className="max-h-72 overflow-y-auto p-1.5">
          {filtered.length === 0 ? (
            <div className="px-3 py-6 text-center text-xs text-ink-muted">
              No matching commands.
            </div>
          ) : (
            filtered.map((item) => {
              let icon: ReactNode = <Command className="h-3.5 w-3.5 text-ink-muted" />;
              if (item.run === "engine") {
                icon = <MonitorCog className="h-3.5 w-3.5 text-accent-text" />;
              }
              if (item.run === "theme") {
                icon =
                  resolvedTheme === "dark" ? (
                    <Sun className="h-3.5 w-3.5 text-warn" />
                  ) : (
                    <Moon className="h-3.5 w-3.5 text-accent-text" />
                  );
              }
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => execute(item)}
                  className="flex w-full cursor-pointer items-center justify-between rounded-lg px-3 py-2 text-left text-sm text-ink-row transition-colors hover:bg-hover hover:text-ink"
                >
                  <span className="flex items-center gap-2.5">
                    {icon}
                    <span>{item.label}</span>
                  </span>
                  <span className="text-[11px] text-ink-muted">{item.group}</span>
                </button>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}
