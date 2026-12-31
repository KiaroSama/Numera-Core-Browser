# Dual-Engine Identity and Environment Parity (Waves 1-9)

Last updated: 2026-12-31 UTC

Numera Core Browser keeps all profile identity derivation, validation, and policy mapping in pure Rust (`core-contracts`, `core-identity`, `core-daemon`, `core-engine-host`, `engine-chromium`, `engine-firefox`) and forwards validated profile settings into thin clean-room C++ hooks in both Numera Chromium (`158.0.8127.88` Linux / `159.0.8154.34` Windows) and Numera Firefox (`161.0` Linux and Windows).

- **v0.9.0 Apple persona parity, Chromium icon & taskbar fix, and stock-cost timing parity (Wave 9):** Adds 3 clean-room Chromium patches (`0028`-`0030`, plus updated `0005` for `numera-navigator-vendor` and `numera-webgpu-{vendor,architecture,description}`: duplicate `string_util.h` cleanup, WebGPU `GPUAdapterInfo` overrides, and `any-pointer`/`any-hover` media query parity) and replaces `default_200_percent/chromium/product_logo_{16,32}.png` and `chromium/win/app_list.ico` with real PNG-decoding verification in `tools/xtask`. Adds 4 clean-room Firefox patches (`0029`-`0032`: system UI font sizing/weight parity for `-apple-system`/`Segoe UI`/`Roboto`, `TouchEvent::PrefEnabled`, `WebAuthnHandler::IsUVPAA`, and stock-cost timing parity in `Navigator::HardwareConcurrency`). Total: **30 Chromium patches**, **32 Firefox patches**.

- **v0.8.1 branding, startup/window placement, and privacy parity (Wave 8):** Adds 4 clean-room Firefox patches (`0025`-`0028`: `Numera Firefox` branding + Latin-1 `module.ver` `CompanyName`, proxy filter after PAC failure, `OffscreenCanvas` WebGL2 pref guard, and window placement guard) plus multi-resolution `Numera Firefox` icons, and 5 clean-room Chromium patches (`0023`-`0027`: `Numera Chromium` branding strings keeping `chrome.exe`/`chrome` and `User-Agent`/`Sec-CH-UA` intact, disable intranet redirect detector, disable FedCM by default, remove PAC size limit, and disable Crashpad upload) plus multi-resolution `Numera Chromium` icons.

- **v0.8.0 clean-room privacy, proxy-DNS, extension-policy, and font parity (Wave 7):** Adds 5 clean-room Firefox patches (`0020`-`0024`: TRR proxy DNS prefetch guard, opt-in private-context addon permission policy, opt-in addon new-tab/options-page block policy, worker-safe `StaticPrefs::numera_identity_font_systemUi` hook, and non-negative headless window origin coherence) and 3 clean-room Chromium patches (`0020`-`0022`: disable background GCM client check-ins/MCS connections, disable WebRTC diagnostic text log uploader with `kWebRtcTextLogCollectionAllowed=false`, and disable unsolicited avatar downloads and MEI preload data dependencies).

- **v0.7.0 clean-room privacy, memory, and telemetry hardening (Wave 6):** Adds 5 clean-room Firefox patches (`0015`-`0019`: push-on-demand connection, idle window memory trim, extension startup GC, compile-time data-reporting disable with no third-party vendor branding, and process-title `environ` leak guard) and 2 clean-room Chromium patches (`0018`-`0019`: disable update/RLZ pings and disable autofill crowdsourcing pings).

- **v0.6.0 clean-room telemetry, privacy, and cross-OS rendering parity (18 surfaces):** Adds `line_break_style`, `emoji_fallback_font`, `headless_window_frame`, and `telemetry_disabled` across `core-contracts`, `core-identity`, `engine-chromium`, and `engine-firefox`, plus 2 macOS desktop presets (8 total across 5 OS families). Chromium adds `0016` (disable network-time query pings and background variations fetches) and `0017` (bidirectional `--numera-line-break-crlf` override inside `BlobData::AppendText`), plus `enable_reporting = false` and `enable_mdns = false` in build configs. Firefox adds `0013` (pref-gated onboarding and Nimbus/Normandy opt-out, SessionStore popup-close guard, Linux `environ` zeroing) and `0014` (`numera.identity.lineBreak.crlf` override in `BlobSet` and `nsPlainTextSerializer`), plus `MOZ_TELEMETRY_REPORTING=` and `MOZ_DATA_REPORTING=` in `.mozconfig`.

- **v0.5.0 clean-room 4-browser parity & SOCKS5 UDP relay:** `crates/core-contracts/src/identity_parity.rs`, `crates/core-identity/src/resolve/`, `crates/engine-chromium/src/identity_parity.rs`, and `crates/engine-firefox/src/identity_parity.rs` add 14 validated, additive parity surfaces (`http_client_hints`, `webgl_params`, `audio_profile`, `media_codecs`, `battery`, `network_info`, `match_media`, `screen_orientation`, `webrtc_public_ip`, `client_rects_noise`, `system_ui_font`, `webauthn_uvpaa`, `bluetooth_available`, `storage_quota_mib`) with strict IP/header/delimiter validation, deterministic `client_rects_seed` derivation, process-local switch caching in Blink (`0005`), and cohesive per-OS font lists (`cohesive_os_fonts`). `crates/core-network/src/udp_relay.rs` adds RFC 1928 SOCKS5 `UDP ASSOCIATE` loopback relay with fragment rejection and fail-closed auth handling.
- **v0.4.0 clean-room control-plane coherence:** `crates/core-identity/src/resolve/` enforces fail-closed IANA timezone validation (`validate_timezone`), trims and deduplicates `font_allowlist` while preserving CSS generic families (`normalize_font_allowlist`), checks software-renderer WebGL mismatches (`is_software_renderer_name` / `webgl_coherence_warnings`), and flags desktop `touch == true` pointer/hover mismatches (`desktop_touch_pointer_warnings`).

- **Patch series inventory:** Chromium has 30 patches (`0001`-`0030`) in `engines/chromium/patches/series.json`; Firefox has 32 patches (`0001`-`0032`) in `engines/firefox/patches/series.json`. All 55 Wave 8 patches compiled cleanly in `v0.8.1`; Wave 9 (62 patches total) adds Apple persona and stock-cost parity for `v0.9.0`.
- **Honest capability reporting:** `EngineCapabilities::chromium_default()` and `firefox_default()` advertise only surfaces already verified in live compiled browser binaries. New capability names move into the default advertised set only after compiled binaries pass live `tests/browser-e2e/src/run-e2e.ts` verification.

## Implemented Waves 1-3 Parity Matrix

| Wave | Surface | Rust Control Plane & Policy | Chromium (`158` / `159`) | Firefox (`161.0`) |
| --- | --- | --- | --- | --- |
| Infra | Cross-OS / Worker-Safe Delivery | `WorkerBootstrap.chromium_env`, validated `--numera-*` + `NUMERA_*` allowlists, `numera.identity.*` prefs | `0005`: `RenderProcessHostImpl` `kSwitchNames[]` (35 switches) + `platform/numera_identity.{h,cc}` | `0004`: `libpref` `"numera"` `StaticPrefs` group (`RelaxedAtomicInt32` + `DataMutexString`, `mirror: always`) |
| Wave 1 | Timezone (Windows + Linux, Window + Worker) | `IdentityRequest.timezone`, `EffectiveIdentity.timezone`, `TZ` + engine hook | `0006`: `TimeZoneController` (`Init`, `GetCurrentTimezoneId`, `OnTimeZoneChange`) | `0005`: `nsXPConnect::InitGlobalObjectOptions` (`setTimeZoneOverride`) |
| Wave 1 | Locale / Languages | `IdentityRequest.language`, `EffectiveIdentity.language` | `--lang` + `0006`: `navigator_language.cc` (`ParseAndSanitize`) | Native `intl.accept_languages`, `intl.locale.requested` + `0005` (`setLocaleOverride`) |
| Wave 1 | Post-Permission Geolocation | `GeolocationRequest` (validated lat/lon/accuracy) | `0007`: `core/geolocation/geolocation.cc` (`CreateGeoposition`, runs only after browser permission grant) | Native `geo.enabled=true`, OS providers disabled, `geo.provider.network.url=data:application/json,...` |
| Wave 1 | WebRTC IP / Proxy Isolation | `WebRtcIpPolicy` + proxy relay enforcement | Native `--force-webrtc-ip-handling-policy` (`disable_non_proxied_udp` when proxied) | Native `media.peerconnection.ice.{no_host,default_address_only,obfuscate_host_addresses,proxy_only_if_behind_proxy}`, `socks_remote_dns` |
| Wave 2 | Font Allowlist | `IdentityRequest.font_allowlist` | `0008`: `platform/fonts/font_cache.cc` (preserves CSS generic families) | Native `font.system.whitelist` (`gfxPlatformFontList.cpp`) |
| Wave 2 | Canvas & OffscreenCanvas Deterministic Seed | `canvas_noise` -> HMAC/SHA-256 `canvas_seed` from `IdentitySeed` | `0009`: `base_rendering_context_2d.cc` (`getImageData`) + `html_canvas_element.cc` (`toDataURL`) | `0006`: `nsRFPService.cpp` (`GenerateCanvasKeyFromImageData` + `GetFingerprintingRandomizationKeyAsString`) + native RFP canvas overrides |
| Wave 2 | AudioContext Deterministic Seed | `audio_noise` -> deterministic `audio_seed` | `0009`: `audio_buffer.{h,cc}` (JS `getChannelData` + `copyFromChannel`, idempotent, preserves silence) | `0006`: `AudioBuffer.{h,cpp}` (`RestoreJSChannelData` + `CopyFromChannel` shared channels, preserves silence) |
| Wave 2 | WebGL / WebGL2 / Offscreen WebGL | `webgl_vendor`, `webgl_renderer`, `webgl_max_texture_size` | `0003`: `webgl_rendering_context_base.cc` (shared by WebGL1, WebGL2, OffscreenCanvas) | Native `webgl.override-unmasked-*` + `0003`: `ClientWebGLContext.cpp` (`StaticPrefs` + `LOCAL_GL_MAX_TEXTURE_SIZE`) |
| Wave 2 | MediaDevices Filter | `MediaDevicesMode` (`default`, `minimal_labels`, `empty`) | `0010`: `media_devices.cc` (`DevicesEnumerated`) | `0007`: `MediaDevices.cpp` (`FilterExposedDevices`) |
| Wave 2 | SpeechSynthesis Voices | `speech_voices` allowlist | `0010`: `speech_synthesis.cc` (`OnSetVoiceList`) | `0007`: `SpeechSynthesis.cpp` (`GetVoices`) |
| Wave 3 | UA / Client Hints / Platform | `UserAgentClientHintsRequest`, `desktop_os_profile` | `--user-agent`, `0001`: `navigator_ua.cc` (full `NavigatorUAData`), `0011`: `navigator_base.cc` (`platform`) | Native `general.{useragent,platform,oscpu}.override` (worker-propagated) |
| Wave 3 | Hardware / Memory / Touch | `hardware_concurrency`, `device_memory_gib`, `max_touch_points` | `0011`: `navigator_base.cc` (window + worker), `navigator_device_memory.cc`, `navigator_events.cc` | `0008`: `RuntimeService.cpp` (`ClampedHardwareConcurrency`, window + worker), `0002`: `Navigator.cpp` (`MaxTouchPoints`) |
| Wave 3 | Screen & Window Geometry | `screen`, `color_depth`, `screen_avail_offset`, `window_outer`, `window_position` | `0002`: `screen.cc` (`width/height/colorDepth/avail*`), `0011`: `local_dom_window.cc` (`outer*/screenX/Y`) | `0001`: `nsScreen.cpp` (`PixelDepth`, `GetRect`, `GetAvailRect`), `0008`: `nsGlobalWindowOuter.cpp` (`GetOuterSize`, `GetScreenXY`) |

## Wave 4 Clean-Room Additions (v0.5.0)

| Wave | Surface | Rust Control Plane | Chromium (`158` / `159`) | Firefox (`161.0`) |
| --- | --- | --- | --- | --- |
| Wave 4 | HTTP Client Hints & headers | `http_client_hints` (CR/LF rejected) | `0005` + `0013`: `Accept-Language`, `Sec-CH-UA*`, per-context `User-Agent` | `0004` + `0009`: `nsHttpHandler` header parity |
| Wave 4 | Canvas `toBlob` / `OffscreenCanvas` / WebGL2 params | `webgl_params` | `0012`: `toBlob`, `convertToBlob`, F16/float guard, `MAX_VIEWPORT_DIMS`, anisotropy, extensions allowlist | `0010`: `toBlob`, `OffscreenCanvas`, WebGL2 params & extensions allowlist |
| Wave 4 | Audio profile & media codecs | `audio_profile`, `media_codecs` | `0014`: `AudioContext` `sampleRate`/`baseLatency`, `canPlayType`/`MediaSource` codecs | `0011`: `AudioContext` & `canPlayType` codec policy |
| Wave 4 | Battery, NetworkInfo, `matchMedia`, Orientation | `battery`, `network_info`, `match_media`, `screen_orientation` | `0015`: `getBattery`, `navigator.connection`, `matchMedia`, `screen.orientation`/`devicePixelRatio` | `0012`: `BatteryManager`, `NetworkInformation`, `MediaQueryList`, `ScreenOrientation` |
| Wave 4 | SOCKS5 `UDP ASSOCIATE` relay | `core-network/src/udp_relay.rs` | Loopback RFC 1928 relay (fragment rejection, fail-closed auth) | Loopback RFC 1928 relay (fragment rejection, fail-closed auth) |
| Wave 4b | WebRTC public IP override | `webrtc_public_ip` (validated `IpAddr`, rejects unspecified/multicast) | `0005` + `0015`: `--numera-webrtc-public-ip` | `0004` + `0012`: `numera.identity.webrtc.publicIp` |
| Wave 4b | ClientRects deterministic seed | `client_rects_noise` -> SHA-256 `client_rects_seed` | `0005` + `0012`: `--numera-client-rects-seed` | `0004` + `0010`: `numera.identity.clientRects.seed` |
| Wave 4b | System UI font & cohesive OS fonts | `system_ui_font` + `cohesive_os_fonts()` | `0005` + `0012`: `--numera-system-ui-font` | `0004` + `0010`: `numera.identity.font.systemUi` |
| Wave 4b | WebAuthn UVPAA toggle | `webauthn_uvpaa` | `0005` + `0015`: `--numera-webauthn-uvpaa` | `0004` + `0012`: `numera.identity.webauthn.uvpaa` |
| Wave 4b | Bluetooth availability toggle | `bluetooth_available` | `0005` + `0015`: `--numera-bluetooth-available` | `0004` + `0012`: `numera.identity.bluetooth.available` |
| Wave 4b | Storage quota cap (MiB) | `storage_quota_mib` (`16..=1_048_576`) | `0005` + `0012`: `--numera-storage-quota-mib` | `0004` + `0010`: `numera.identity.storage.quotaMib` |
| Wave 5 (v0.6.0) | Bidirectional `Blob`/serializer line-break parity | `line_break_style` (`crlf`/`lf`) | `0005` + `0017`: `BlobData::AppendText` (`--numera-line-break-crlf`) | `0004` + `0014`: `BlobSet.cpp` + `nsPlainTextSerializer.cpp` |
| Wave 5 (v0.6.0) | Emoji fallback & headless frame insets | `emoji_fallback_font`, `headless_window_frame` | `0005`: `--numera-emoji-font`, `--numera-headless-frame` | `0004`: `numera.identity.font.emojiFallback`, `headless.frameInset*` |
| Wave 5 (v0.6.0) | Telemetry & housekeeping hardening | `telemetry_disabled` + build config flags | `0016`: `network_time_tracker.cc`, `variations_service.cc` + GN flags | `0013`: onboarding, Nimbus/Normandy, SessionStore guard, Linux `environ` zeroing |

## 4-Browser Legitimate Parity Matrix (v0.5.0)

| Reference Browser | Implemented Legitimate Surface | Numera Field / Helper | Engines |
| --- | --- | --- | --- |
| Camoufox / Camoucat | WebRTC public IP spoof (`webrtc-ip-spoofing`) | `webrtc_public_ip` | Chromium `0005`/`0015`, Firefox `0004`/`0012` |
| Camoufox / Camoucat | ClientRects noise (`anti-font-fingerprinting`) | `client_rects_noise` -> `client_rects_seed` | Chromium `0005`/`0012`, Firefox `0004`/`0010` |
| Camoufox / Camoucat | System UI font (`system-ui-font-spoofing`) + cohesive OS fonts | `system_ui_font`, `cohesive_os_fonts()` | Chromium `0005`/`0012`, Firefox `0004`/`0010` |
| Camoufox / Camoucat | WebAuthn client capabilities (`webauthn-client-capabilities`) | `webauthn_uvpaa` | Chromium `0005`/`0015`, Firefox `0004`/`0012` |
| Camoufox / Camoucat | Switch-value lookup caching (#1295/#984) | Process-local cache in `numera_identity.cc` | Chromium `0005` |
| Camoufox / Camoucat | HTTP client hints, WebGL2 params, audio profile, media codecs, battery, netinfo, `matchMedia`, orientation | Wave 4 parity fields (8 surfaces) | Chromium `0012`-`0015`, Firefox `0009`-`0012` |
| CloakBrowser | WebRTC IP flag (`--fingerprint-webrtc-ip`) | `webrtc_public_ip` | Chromium `0005`/`0015`, Firefox `0004`/`0012` |
| CloakBrowser | Bluetooth availability (`--fingerprint-bluetooth`) | `bluetooth_available` | Chromium `0005`/`0015`, Firefox `0004`/`0012` |
| Ungoogled-Chromium | Incognito/profile storage quota (`incognito-storage-quota`) | `storage_quota_mib` (`16..=1_048_576`) | Chromium `0005`/`0012`, Firefox `0004`/`0010` |
| GoLogin / Orbita | Cohesive OS profile fonts (incl. Windows dialogs + Arabic/Persian), deterministic Canvas/Audio/WebGL, SOCKS5 UDP relay | `cohesive_os_fonts()`, Waves 1-4 + `udp_relay.rs` | Chromium & Firefox |

## Compiled Binary Verification (v0.9.0)

- **All 4 patched `v0.9.0` (Wave 9) engine binaries compiled and packaged:**
  - Numera Firefox 161.0 Linux (free GitHub-hosted Ubuntu 26.04): run `52903049783` (`82,808,908` bytes, `firefox-dev-unsigned-linux_x86_64`)
  - Numera Firefox 161.0 Windows (GCP Spot `northamerica-northeast2-a / n2-standard-8`): run `52966182282` (`121,989,880` bytes, `firefox-dev-unsigned-windows_x86_64`)
  - Numera Chromium 158.0.8127.88 Linux (GCP Spot `northamerica-northeast2-c / n2-standard-8`, `stage_index=2`, Pass 2c incremental): run `52953605707` (`290,480,343` bytes, `chromium-dev-unsigned-package-linux_x86_64-1`)
  - Numera Chromium 159.0.8154.34 Windows (GCP Spot `northamerica-northeast2-a / n2-standard-8`, `stage_index=8`, Pass 2 incremental): run `53023375287` (`286,332,806` bytes, `chromium-dev-unsigned-package-windows_x86_64-1`)
- Patch series includes 30 Chromium patches (`0001`-`0030`) and 32 Firefox patches (`0001`-`0032`). All 62 patches apply cleanly and compiled across Linux and Windows.
- **Live dual-engine E2E (`52965905438`):** **13/13 PASS (0 skips, 0 failures)** against both compiled `v0.9.0` Linux packages (`source_compiled_numera`), including `blink_apple_persona_patches` and `gecko_apple_persona_patches`. Headless startup: Numera Chromium `689.08 ms` (`dom=741.27 ms`, `elapsed=944.62 ms`, `rss=306.83 MiB`) vs unmodified Chrome `9750.02 ms` (`dom=9936.33 ms`, `elapsed=10222.84 ms`, `rss=211.72 MiB`); Numera Firefox `405.96 ms` (`dom=512.85 ms`, `elapsed=832.52 ms`, `rss=271.62 MiB`) vs unmodified Firefox `8190.72 ms` (`dom=8518.19 ms`, `elapsed=9480.30 ms`, `rss=238.00 MiB`).

Prior `v0.8.1` compiled baseline: Firefox Linux `52502105937`, Firefox Windows `52514329961`, Chromium Linux `52629157804`, Chromium Windows `52737219833`, E2E `52643999661`.

Prior `v0.8.0` compiled baseline: Firefox Linux `52252031271`, Firefox Windows `52336614387`, Chromium Linux `52320341795`, Chromium Windows `52447544382`, E2E `52336387093`.
Prior `v0.7.0` compiled baseline: Firefox Linux `51903006441`, Firefox Windows `51914639088`, Chromium Linux `52055029099`, Chromium Windows `52189890115`, E2E `52073785215`.
Prior `v0.6.0` compiled baseline: Firefox Linux `51663995500`, Firefox Windows `51663999936`, Chromium Linux `51672824822`, Chromium Windows `51664009100`, E2E `51684076937`.
Prior `v0.5.0` compiled baseline: Firefox Linux `51578157109`, Firefox Windows `51578164082`, Chromium Linux `51611680323`, Chromium Windows `51611685283`, E2E `51623292486`.

## Features Intentionally Not Implemented (Excluded Scope)

The following categories from Camoufox/Camoucat, CloakBrowser, Ungoogled-Chromium, and GoLogin/Orbita are explicitly excluded from Numera Core Browser and will not be copied or implemented:

1. **Anti-detection, automation hiding, and CAPTCHA evasion:**
   - CAPTCHA solvers and challenge-bypass drivers (e.g., Turnstile/reCAPTCHA auto-solvers)
   - `debugger-invisible-to-content` (hiding DevTools/debugger inspection from page scripts)
   - `trusted-automation-events` (forging `isTrusted` on synthetic input events)
   - `shadow-root-bypass` (exposing closed Shadow DOM roots for stealth scraping)
   - `window-setter-seal` and `isolated-world-global-order` (obfuscating automation hooks and global property order)
   - `input-coalescing-parity`, `input-timestamp-tick`, `wheel-native-ticks`, `drag-source-events`, `popup-blocker-parity`, `no-css-animations`, `chromeutil`, `webdriver-bidi-app-name`
   - `playwright/0-playwright` and `playwright/1-leak-fixes` (custom Juggler stealth protocol fork)
   - Humanized mouse movement / CAPTCHA challenge solvers (note: even in Camoufox, mouse humanization lives in external Python driver libraries, not in C++ browser patches).
2. **External host wrappers, virtual displays, and out-of-matrix OS targets:**
   - Python launcher/CLI, GeoIP database auto-downloader, and Camoufox addon manager
   - Virtual display / headless compositor shims (`virtual-display-claimed-screen`, `virtual-display-off-root-not-occluded`, `pointer-lock-offscreen`, `headless-software-webgl`)
   - `macos-sandbox-crash-fix` (macOS is outside Numera's 4-target Windows/Linux 64-bit matrix)
   - Low-level Windows OS emulation patches (`windows-crt-math`, `windows-keyboard`, `native-line-break`, `cpu-vendor-estimates`, `user-agent-app-name`).
3. **Remaining Camoufox / LibreWolf / Ghostery fork-specific items (not ported):**
   - `about-pages-parity`, `all-addons-private-mode`, `bundled-remote-settings`, `camoufox-window-module`, `config`, `contentaccessible-parity`, `cross-process-storage`, `disable-extension-newtab`, `push-connect-on-demand` (runtime pref disabled only), `rust-vendor-unknown-fallback`, `windows-exe-manifest`.
