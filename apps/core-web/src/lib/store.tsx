"use client";

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { ReactNode } from "react";
import { FALLBACK_SNAPSHOT } from "./fallback";
import { desktopApi, isTauriRuntime } from "./tauri";
import { applyFontScaleDom, applyThemeDom, applyThemeWithSweep, resolveThemeMode } from "./theme";
import type {
  AppSnapshot,
  EngineFamily,
  OsFamily,
  ResolvedTheme,
  ThemeMode,
  UiView,
  WebsiteAppearance,
} from "./types";

interface ToastItem {
  id: number;
  message: string;
  tone: "ok" | "warn" | "error";
}

interface AppContextValue {
  state: AppSnapshot;
  loading: boolean;
  sidebarCollapsed: boolean;
  commandOpen: boolean;
  toasts: Array<ToastItem>;
  resolvedTheme: ResolvedTheme;
  toggleSidebar: () => void;
  setCommandOpen: (open: boolean) => void;
  pushToast: (message: string, tone?: "ok" | "warn" | "error") => void;
  dismissToast: (id: number) => void;
  switchView: (view: UiView) => void;
  setThemeMode: (mode: ThemeMode) => void;
  toggleTheme: () => void;
  setFontScale: (scale: number) => void;
  selectOsFamily: (os: OsFamily) => void;
  selectPreset: (presetId: string) => void;
  toggleOrientation: (portrait: boolean) => void;
  launchEngine: (engine: EngineFamily) => void;
  createProfile: (name: string, engine: EngineFamily) => void;
  startProfile: (profileId: string) => void;
  stopProfile: (profileId: string) => void;
  deleteProfile: (profileId: string) => void;
  setWebsiteAppearance: (profileId: string, appearance: WebsiteAppearance) => void;
  inspectCache: () => void;
  purgeCache: (dryRun: boolean) => void;
  refreshDiagnostics: () => void;
  checkUpdates: () => void;
  openExternalUrl: (url: string) => void;
}

const AppContext = createContext<AppContextValue | null>(null);

export function AppProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<AppSnapshot>(FALLBACK_SNAPSHOT);
  const [loading, setLoading] = useState(() => isTauriRuntime());
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [commandOpen, setCommandOpen] = useState(false);
  const [toasts, setToasts] = useState<Array<ToastItem>>([]);
  const [resolvedTheme, setResolvedTheme] = useState<ResolvedTheme>(() =>
    resolveThemeMode("system"),
  );
  const fontScaleRef = useRef(state.font_scale);
  const presetsRef = useRef(state.presets);
  const startupRetryGeneration = useRef(0);

  useEffect(() => {
    fontScaleRef.current = state.font_scale;
  }, [state.font_scale]);

  useEffect(() => {
    presetsRef.current = state.presets;
  }, [state.presets]);

  const pushToast = useCallback((message: string, tone: "ok" | "warn" | "error" = "ok") => {
    const id = Date.now() + Math.floor(Math.random() * 1000);
    setToasts((prev) => [...prev.slice(-2), { id, message, tone }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((item) => item.id !== id));
    }, 4500);
  }, []);

  const dismissToast = useCallback((id: number) => {
    setToasts((prev) => prev.filter((item) => item.id !== id));
  }, []);

  const applySnapshot = useCallback(
    (next: AppSnapshot, announce = false) => {
      startupRetryGeneration.current += 1;
      setState(next);
      setResolvedTheme((prev) => {
        const resolved = next.resolved_theme;
        if (prev !== resolved) {
          applyThemeWithSweep(resolved, prev);
        } else {
          applyThemeDom(resolved);
        }
        return resolved;
      });
      applyFontScaleDom(next.font_scale);
      if (announce && next.status_message) {
        pushToast(next.status_message, "ok");
      }
    },
    [pushToast],
  );

  const runAction = useCallback(
    async (action: () => Promise<AppSnapshot>, announce = false) => {
      if (!isTauriRuntime()) {
        return;
      }
      // Even an outstanding action may already have changed optimistic UI state.
      // Invalidate only the older background startup retry, not action responses.
      startupRetryGeneration.current += 1;
      try {
        const next = await action();
        applySnapshot(next, announce);
      } catch (error) {
        const msg = error instanceof Error ? error.message : String(error);
        pushToast(msg || "Action could not be completed.", "error");
      }
    },
    [applySnapshot, pushToast],
  );

  useEffect(() => {
    applyThemeDom(resolvedTheme);
  }, [resolvedTheme]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }

    let cancelled = false;
    let retryTimer: number | undefined;
    let unlisten: (() => void) | undefined;

    void import("@tauri-apps/api/event")
      .then(({ listen }) =>
        listen<AppSnapshot>("numera-state", (ev) => {
          if (!cancelled) {
            applySnapshot(ev.payload, false);
          }
        }),
      )
      .then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {});

    void (async () => {
      try {
        const snap = await desktopApi.getAppState();
        if (!cancelled) {
          applySnapshot(snap, false);
          if (!snap.daemon_connected) {
            const generation = startupRetryGeneration.current;
            retryTimer = window.setTimeout(() => {
              if (cancelled || startupRetryGeneration.current !== generation) {
                return;
              }
              void desktopApi
                .getAppState()
                .then((refreshed) => {
                  if (!cancelled && startupRetryGeneration.current === generation) {
                    applySnapshot(refreshed, false);
                  }
                })
                .catch(() => {});
            }, 900);
          }
        }
      } catch (error) {
        const msg = error instanceof Error ? error.message : String(error);
        if (!cancelled) {
          pushToast(msg || "Could not load desktop state.", "error");
        }
      } finally {
        if (!cancelled) {
          setLoading(false);
          window.requestAnimationFrame(() => {
            void desktopApi.revealWindow();
          });
        }
      }
    })();

    return () => {
      cancelled = true;
      if (retryTimer !== undefined) {
        window.clearTimeout(retryTimer);
      }
      if (unlisten) {
        unlisten();
      }
    };
  }, [applySnapshot, pushToast]);

  const setThemeMode = useCallback(
    (mode: ThemeMode) => {
      const nextResolved = resolveThemeMode(mode);
      setResolvedTheme((prev) => {
        applyThemeWithSweep(nextResolved, prev);
        return nextResolved;
      });
      setState((prev) => ({ ...prev, theme_mode: mode, resolved_theme: nextResolved }));
      if (isTauriRuntime()) {
        void runAction(() => desktopApi.setThemeMode(mode), false);
      }
    },
    [runAction],
  );

  const toggleTheme = useCallback(() => {
    setThemeMode(resolvedTheme === "dark" ? "light" : "dark");
  }, [resolvedTheme, setThemeMode]);

  const switchView = useCallback(
    (view: UiView) => {
      setState((prev) => ({ ...prev, view }));
      if (isTauriRuntime()) {
        void runAction(() => desktopApi.switchView(view), false);
      }
    },
    [runAction],
  );

  const setFontScale = useCallback(
    (scale: number) => {
      const clamped = Math.max(0.85, Math.min(1.3, Math.round(scale * 100) / 100));
      applyFontScaleDom(clamped);
      setState((prev) => ({ ...prev, font_scale: clamped }));
      if (isTauriRuntime()) {
        void runAction(() => desktopApi.setFontScale(clamped), false);
      }
    },
    [runAction],
  );

  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "k") {
        ev.preventDefault();
        setCommandOpen((prev) => !prev);
      } else if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "b") {
        ev.preventDefault();
        setSidebarCollapsed((prev) => !prev);
      } else if ((ev.ctrlKey || ev.metaKey) && (ev.key === "=" || ev.key === "+")) {
        ev.preventDefault();
        setFontScale(fontScaleRef.current + 0.05);
      } else if ((ev.ctrlKey || ev.metaKey) && ev.key === "-") {
        ev.preventDefault();
        setFontScale(fontScaleRef.current - 0.05);
      } else if ((ev.ctrlKey || ev.metaKey) && ev.key === "0") {
        ev.preventDefault();
        setFontScale(1);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [setFontScale]);

  const toggleSidebar = useCallback(() => setSidebarCollapsed((prev) => !prev), []);

  const selectOsFamily = useCallback(
    (os: OsFamily) => {
      const firstPreset = presetsRef.current.find((p) => p.os_family === os);
      setState((prev) => ({
        ...prev,
        selected_os: os,
        selected_preset_id: firstPreset?.preset_id ?? prev.selected_preset_id,
        portrait: firstPreset ? firstPreset.orientation === "portrait" : prev.portrait,
      }));
      if (isTauriRuntime()) {
        void runAction(() => desktopApi.selectOsFamily(os), false);
      }
    },
    [runAction],
  );

  const selectPreset = useCallback(
    (presetId: string) => {
      const found = presetsRef.current.find((p) => p.preset_id === presetId);
      setState((prev) => ({
        ...prev,
        selected_preset_id: presetId,
        portrait: found ? found.orientation === "portrait" : prev.portrait,
      }));
      if (isTauriRuntime()) {
        void runAction(() => desktopApi.selectPreset(presetId), false);
      }
    },
    [runAction],
  );

  const toggleOrientation = useCallback(
    (portrait: boolean) => {
      setState((prev) => ({ ...prev, portrait }));
      if (isTauriRuntime()) {
        void runAction(() => desktopApi.toggleOrientation(portrait), false);
      }
    },
    [runAction],
  );

  const launchEngine = useCallback(
    (engine: EngineFamily) => {
      if (isTauriRuntime()) {
        void runAction(() => desktopApi.launchEngine(engine), true);
      } else {
        pushToast(
          `Preview mode: ${engine === "chromium" ? "Numera Chromium" : "Numera Firefox"} launch simulated.`,
        );
      }
    },
    [pushToast, runAction],
  );

  const createProfile = useCallback(
    (name: string, engine: EngineFamily) => {
      if (isTauriRuntime()) {
        void runAction(() => desktopApi.createProfile(name, engine), true);
      }
    },
    [runAction],
  );

  const startProfile = useCallback(
    (profileId: string) => {
      if (isTauriRuntime()) {
        void runAction(() => desktopApi.startProfile(profileId), true);
      }
    },
    [runAction],
  );

  const stopProfile = useCallback(
    (profileId: string) => {
      if (isTauriRuntime()) {
        void runAction(() => desktopApi.stopProfile(profileId), true);
      }
    },
    [runAction],
  );

  const deleteProfile = useCallback(
    (profileId: string) => {
      if (isTauriRuntime()) {
        void runAction(() => desktopApi.deleteProfile(profileId), true);
      }
    },
    [runAction],
  );

  const setWebsiteAppearance = useCallback(
    (profileId: string, appearance: WebsiteAppearance) => {
      if (isTauriRuntime()) {
        void runAction(() => desktopApi.setWebsiteAppearance(profileId, appearance), true);
      }
    },
    [runAction],
  );

  const inspectCache = useCallback(() => {
    if (isTauriRuntime()) {
      void runAction(() => desktopApi.inspectCache(), false);
    }
  }, [runAction]);

  const purgeCache = useCallback(
    (dryRun: boolean) => {
      if (isTauriRuntime()) {
        void runAction(() => desktopApi.purgeCache(dryRun), true);
      }
    },
    [runAction],
  );

  const refreshDiagnostics = useCallback(() => {
    if (isTauriRuntime()) {
      void runAction(() => desktopApi.refreshDiagnostics(), false);
    }
  }, [runAction]);

  const checkUpdates = useCallback(() => {
    if (isTauriRuntime()) {
      void runAction(() => desktopApi.checkUpdates(), true);
    }
  }, [runAction]);

  const openExternalUrl = useCallback(
    (url: string) => {
      if (isTauriRuntime()) {
        void desktopApi.openExternalUrl(url).catch(() => {
          pushToast("Link could not be opened.", "error");
        });
      }
    },
    [pushToast],
  );

  const value = useMemo<AppContextValue>(
    () => ({
      state,
      loading,
      sidebarCollapsed,
      commandOpen,
      toasts,
      resolvedTheme,
      toggleSidebar,
      setCommandOpen,
      pushToast,
      dismissToast,
      switchView,
      setThemeMode,
      toggleTheme,
      setFontScale,
      selectOsFamily,
      selectPreset,
      toggleOrientation,
      launchEngine,
      createProfile,
      startProfile,
      stopProfile,
      deleteProfile,
      setWebsiteAppearance,
      inspectCache,
      purgeCache,
      refreshDiagnostics,
      checkUpdates,
      openExternalUrl,
    }),
    [
      checkUpdates,
      commandOpen,
      createProfile,
      deleteProfile,
      dismissToast,
      inspectCache,
      launchEngine,
      loading,
      openExternalUrl,
      purgeCache,
      pushToast,
      refreshDiagnostics,
      resolvedTheme,
      selectOsFamily,
      selectPreset,
      setFontScale,
      setThemeMode,
      setWebsiteAppearance,
      sidebarCollapsed,
      startProfile,
      state,
      stopProfile,
      switchView,
      toasts,
      toggleOrientation,
      toggleSidebar,
      toggleTheme,
    ],
  );

  return <AppContext.Provider value={value}>{children}</AppContext.Provider>;
}

export function useApp(): AppContextValue {
  const ctx = useContext(AppContext);
  if (!ctx) {
    throw new Error("useApp must be used inside AppProvider");
  }
  return ctx;
}
