export type UiView = "runtime" | "updates" | "cache" | "diagnostics" | "donate";
export type ThemeMode = "system" | "dark" | "light";
export type ResolvedTheme = "dark" | "light";
export type EngineFamily = "chromium" | "firefox";
export type OsFamily = "windows" | "macos" | "linux" | "android" | "ios";
export type WebsiteAppearance = "follow_profile_default" | "light" | "dark";

export interface PersonaFingerprint {
  user_agent: string;
  navigator_platform: string;
  navigator_vendor: string;
  oscpu: string;
  ua_ch_platform: string;
  ua_ch_platform_version: string;
  ua_ch_model: string | null;
  hardware_concurrency: number;
  device_memory_gb: number;
  webgl_vendor: string;
  webgl_renderer: string;
  webgpu_vendor: string;
  webgpu_architecture: string;
  webgpu_description: string;
  system_ui_font: string;
  font_allowlist: string;
  speech_voices: string;
  color_gamut: string;
  dynamic_range: string;
  webauthn_uvpaa: boolean;
  line_break: string;
}

export interface DevicePresetInfo {
  preset_id: string;
  display_name: string;
  os_family: OsFamily;
  screen_width: number;
  screen_height: number;
  avail_width: number;
  avail_height: number;
  viewport_width: number;
  viewport_height: number;
  device_pixel_ratio: number;
  max_touch_points: number;
  pointer: string;
  hover: string;
  orientation: "portrait" | "landscape";
  is_desktop: boolean;
  emulation_note: string | null;
  fingerprint: PersonaFingerprint;
}

export interface EngineInstallStatus {
  family: EngineFamily;
  display_name: string;
  version: string;
  installed: boolean;
  binary_path: string | null;
  patch_count: number;
  launch_mode_label: string;
}

export interface ProfileRow {
  profile_id: string;
  display_name: string;
  engine_family: EngineFamily;
  device_preset_id: string;
  data_dir: string;
  website_appearance: WebsiteAppearance;
  identity_seed_commitment: string;
  active_session: boolean;
}

export interface CacheCategoryInfo {
  category: string;
  label: string;
  bytes: number;
  file_count: number;
  skipped_locked_count: number;
}

export interface CacheReport {
  inspected: boolean;
  total_bytes: number;
  file_count: number;
  skipped_locked_count: number;
  categories: Array<CacheCategoryInfo>;
}

export interface UpdateComponentInfo {
  component: string;
  display_name: string;
  current_version: string;
  available_version: string | null;
  installed: boolean;
  status: string;
}

export interface DiagnosticsInfo {
  readiness: string;
  host_platform_display: string;
  js_platform: string;
  mcp_tool_count: number;
  daemon_connected: boolean;
  parity_surfaces: Array<string>;
  chromium_path: string | null;
  firefox_path: string | null;
}

export interface WalletInfo {
  asset: string;
  network: string;
  address: string;
}

export interface SupportPayload {
  version: string;
  repository_url: string;
  releases_url: string;
  issues_url: string;
  docs_url: string;
  wallets: Array<WalletInfo>;
}

export interface AppSnapshot {
  version: string;
  view: UiView;
  theme_mode: ThemeMode;
  resolved_theme: ResolvedTheme;
  font_scale: number;
  daemon_connected: boolean;
  selected_os: OsFamily;
  selected_preset_id: string;
  portrait: boolean;
  engines: Array<EngineInstallStatus>;
  presets: Array<DevicePresetInfo>;
  profiles: Array<ProfileRow>;
  cache: CacheReport;
  updates: Array<UpdateComponentInfo>;
  tuf_spec_version: string;
  diagnostics: DiagnosticsInfo;
  support: SupportPayload;
  status_message: string;
}
