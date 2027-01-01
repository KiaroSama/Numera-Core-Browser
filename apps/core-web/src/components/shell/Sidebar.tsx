"use client";

import {
  Activity,
  Download,
  HardDrive,
  HeartHandshake,
  MonitorCog,
  ShieldCheck,
} from "lucide-react";
import { useApp } from "@/lib/store";
import type { UiView } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Hint } from "./Tooltip";

const NAV_ITEMS: Array<{ id: UiView; label: string; icon: typeof MonitorCog }> = [
  { id: "runtime", label: "Runtime & Profiles", icon: MonitorCog },
  { id: "updates", label: "Engines & Updates", icon: Download },
  { id: "cache", label: "Storage & Cache", icon: HardDrive },
  { id: "diagnostics", label: "Diagnostics", icon: Activity },
  { id: "donate", label: "Support & Donate", icon: HeartHandshake },
];

export function Sidebar() {
  const { state, sidebarCollapsed, switchView } = useApp();

  return (
    <aside
      aria-label="Primary navigation"
      className={cn(
        "flex h-full shrink-0 flex-col bg-rail px-2.5 pb-3 pt-2 transition-[width] duration-200 ease-out",
        sidebarCollapsed ? "w-[64px]" : "w-[238px]",
      )}
    >
      <div
        className={cn(
          "mb-3 flex items-center gap-2.5 px-1.5",
          sidebarCollapsed && "justify-center px-0",
        )}
      >
        <img
          src="/icons/logo.svg"
          alt="Numera Core Browser logo"
          width={28}
          height={28}
          className="h-7 w-7 shrink-0 rounded-md"
        />
        {!sidebarCollapsed && (
          <div className="min-w-0 leading-tight">
            <div className="truncate text-[13px] font-semibold text-ink">Numera Core</div>
            <div className="truncate text-[11px] text-ink-muted">Browser Control</div>
          </div>
        )}
      </div>

      <nav className="flex flex-1 flex-col gap-1">
        {NAV_ITEMS.map(({ id, label, icon: Icon }) => {
          const active = state.view === id;
          const btn = (
            <button
              key={id}
              type="button"
              aria-label={label}
              aria-current={active ? "page" : undefined}
              onClick={() => switchView(id)}
              className={cn(
                "flex h-9 w-full cursor-pointer items-center gap-2.5 rounded-lg px-2.5 text-left text-[13px] font-medium transition-colors",
                sidebarCollapsed && "justify-center px-0",
                active
                  ? "bg-accent-dim text-ink"
                  : "text-ink-secondary hover:bg-hover hover:text-ink",
              )}
            >
              <Icon
                className={cn("h-4 w-4 shrink-0", active ? "text-accent-text" : "text-ink-muted")}
                strokeWidth={1.75}
              />
              {!sidebarCollapsed && <span className="truncate">{label}</span>}
            </button>
          );
          return sidebarCollapsed ? (
            <Hint key={id} label={label}>
              {btn}
            </Hint>
          ) : (
            btn
          );
        })}
      </nav>

      <div className={cn("mt-auto flex flex-col gap-2 pt-3", sidebarCollapsed && "items-center")}>
        {!sidebarCollapsed && (
          <div className="flex items-center gap-2 rounded-lg border border-line-subtle bg-elev px-2.5 py-2 text-[11px] text-ink-secondary">
            <ShieldCheck className="h-3.5 w-3.5 shrink-0 text-ok" />
            <span className="truncate">Website theme isolated</span>
          </div>
        )}
        <div
          className={cn(
            "flex items-center justify-between px-1.5 text-[11px] tabular-nums text-ink-muted",
            sidebarCollapsed && "justify-center px-0",
          )}
        >
          {!sidebarCollapsed && <span>Version</span>}
          <span className="font-mono font-medium text-ink-secondary">v{state.version}</span>
        </div>
      </div>
    </aside>
  );
}
