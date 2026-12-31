import type { ResolvedTheme, ThemeMode } from "./types";

interface ViewTransitionDoc {
  startViewTransition?: (cb: () => void) => { finished: Promise<void> };
}

export function resolveThemeMode(mode: ThemeMode): ResolvedTheme {
  if (mode === "dark" || mode === "light") {
    return mode;
  }
  if (typeof window !== "undefined") {
    const initial = (window as Window & { __NUMERA_INITIAL_THEME__?: ResolvedTheme })
      .__NUMERA_INITIAL_THEME__;
    if (initial === "dark" || initial === "light") {
      return initial;
    }
    if (window.matchMedia?.("(prefers-color-scheme: light)").matches) {
      return "light";
    }
  }
  return "dark";
}

export function applyThemeDom(resolved: ResolvedTheme): void {
  if (typeof document === "undefined") {
    return;
  }
  const root = document.documentElement;
  root.setAttribute("data-theme", resolved);
  root.style.colorScheme = resolved;
}

export function applyThemeWithSweep(nextResolved: ResolvedTheme, previous: ResolvedTheme): void {
  const changed = nextResolved !== previous;
  const reduceMotion =
    typeof window !== "undefined" &&
    window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  const doc: (Document & ViewTransitionDoc) | null =
    typeof document !== "undefined" ? document : null;

  if (changed && !reduceMotion && doc && typeof doc.startViewTransition === "function") {
    const dir = nextResolved === "light" ? "ltr" : "rtl";
    document.documentElement.dataset.themeSweep = dir;
    const vt = doc.startViewTransition(() => applyThemeDom(nextResolved));
    void vt.finished.finally(() => {
      delete document.documentElement.dataset.themeSweep;
    });
  } else {
    applyThemeDom(nextResolved);
  }
}

export function clampFontScale(scale: number): number {
  return Math.max(0.85, Math.min(1.3, Math.round(scale * 100) / 100));
}

export function applyFontScaleDom(scale: number): void {
  if (typeof document === "undefined") {
    return;
  }
  document.documentElement.style.fontSize = `${Math.round(clampFontScale(scale) * 14)}px`;
}
