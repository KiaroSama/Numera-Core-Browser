"use client";

import { lazy, Suspense } from "react";
import { AppShell } from "@/components/shell/AppShell";
import { RuntimeView } from "@/components/views/RuntimeView";
import { useApp } from "@/lib/store";

const UpdatesView = lazy(() =>
  import("@/components/views/UpdatesView").then((m) => ({ default: m.UpdatesView })),
);
const CacheView = lazy(() =>
  import("@/components/views/CacheView").then((m) => ({ default: m.CacheView })),
);
const DiagnosticsView = lazy(() =>
  import("@/components/views/DiagnosticsView").then((m) => ({ default: m.DiagnosticsView })),
);
const DonateView = lazy(() =>
  import("@/components/views/DonateView").then((m) => ({ default: m.DonateView })),
);

function ViewFallback() {
  return (
    <div className="flex flex-1 items-center justify-center py-12 text-xs text-ink-muted">
      Loading view…
    </div>
  );
}

export default function HomePage() {
  const { state } = useApp();

  return (
    <AppShell>
      {state.view === "runtime" && <RuntimeView />}
      {state.view === "updates" && (
        <Suspense fallback={<ViewFallback />}>
          <UpdatesView />
        </Suspense>
      )}
      {state.view === "cache" && (
        <Suspense fallback={<ViewFallback />}>
          <CacheView />
        </Suspense>
      )}
      {state.view === "diagnostics" && (
        <Suspense fallback={<ViewFallback />}>
          <DiagnosticsView />
        </Suspense>
      )}
      {state.view === "donate" && (
        <Suspense fallback={<ViewFallback />}>
          <DonateView />
        </Suspense>
      )}
    </AppShell>
  );
}
