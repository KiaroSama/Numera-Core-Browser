"use client";

import type { ReactNode } from "react";
import { CommandPalette } from "./CommandPalette";
import { Sidebar } from "./Sidebar";
import { Titlebar } from "./Titlebar";
import { Toaster } from "./Toaster";
import { TooltipProvider } from "./Tooltip";

/**
 * Seamless desktop shell: outer chrome (#161722 / #f4f5f9) wraps a flush rounded
 * inset panel with clean border joins so the bottom-left corner never gaps (#28).
 */
export function AppShell({ children }: { children: ReactNode }) {
  return (
    <TooltipProvider>
      <div className="nc-shell-enter flex h-screen w-screen flex-col overflow-hidden bg-chrome text-ink-row">
        <Titlebar />
        <div className="flex min-h-0 flex-1 overflow-hidden pr-2 pb-2">
          <Sidebar />
          <main
            id="main-content"
            className="flex min-w-0 flex-1 flex-col overflow-y-auto rounded-xl border border-line-subtle bg-canvas p-6 shadow-[var(--panel-shadow)]"
          >
            {children}
          </main>
        </div>
        <CommandPalette />
        <Toaster />
      </div>
    </TooltipProvider>
  );
}
