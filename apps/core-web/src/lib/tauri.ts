import type {
  AppSnapshot,
  EngineFamily,
  OsFamily,
  ThemeMode,
  UiView,
  WebsiteAppearance,
} from "./types";

interface TauriWindow extends Window {
  __TAURI_INTERNALS__?: unknown;
  __NUMERA_INITIAL_THEME__?: "dark" | "light";
  __NUMERA_AUDIT_VIEW__?: UiView;
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && Boolean((window as TauriWindow).__TAURI_INTERNALS__);
}

type InvokeArgs = Record<string, string | number | boolean | null | undefined>;

async function tauriInvoke<T>(cmd: string, args?: InvokeArgs): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

export const desktopApi = {
  getAppState: () => tauriInvoke<AppSnapshot>("get_app_state"),
  switchView: (view: UiView) => tauriInvoke<AppSnapshot>("switch_view", { view }),
  setThemeMode: (mode: ThemeMode) => tauriInvoke<AppSnapshot>("set_theme_mode", { mode }),
  setFontScale: (scale: number) => tauriInvoke<AppSnapshot>("set_font_scale", { scale }),
  selectOsFamily: (os: OsFamily) => tauriInvoke<AppSnapshot>("select_os_family", { os }),
  selectPreset: (presetId: string) => tauriInvoke<AppSnapshot>("select_preset", { presetId }),
  toggleOrientation: (portrait: boolean) =>
    tauriInvoke<AppSnapshot>("toggle_orientation", { portrait }),
  launchEngine: (engine: EngineFamily) => tauriInvoke<AppSnapshot>("launch_engine", { engine }),
  createProfile: (name: string, engine: EngineFamily) =>
    tauriInvoke<AppSnapshot>("create_profile", { name, engine }),
  startProfile: (profileId: string) => tauriInvoke<AppSnapshot>("start_profile", { profileId }),
  stopProfile: (profileId: string) => tauriInvoke<AppSnapshot>("stop_profile", { profileId }),
  deleteProfile: (profileId: string) => tauriInvoke<AppSnapshot>("delete_profile", { profileId }),
  setWebsiteAppearance: (profileId: string, appearance: WebsiteAppearance) =>
    tauriInvoke<AppSnapshot>("set_website_appearance", { profileId, appearance }),
  inspectCache: () => tauriInvoke<AppSnapshot>("inspect_cache"),
  purgeCache: (dryRun: boolean) => tauriInvoke<AppSnapshot>("purge_cache", { dryRun }),
  refreshDiagnostics: () => tauriInvoke<AppSnapshot>("refresh_diagnostics"),
  checkUpdates: () => tauriInvoke<AppSnapshot>("check_updates"),
  openExternalUrl: (url: string) => tauriInvoke<void>("open_external_url", { url }),
  revealWindow: () => tauriInvoke<void>("reveal_window"),
  windowMinimize: () => tauriInvoke<void>("window_minimize"),
  windowToggleMaximize: () => tauriInvoke<boolean>("window_toggle_maximize"),
  windowClose: () => tauriInvoke<void>("window_close"),
};
