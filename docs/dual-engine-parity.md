# Dual-Engine Identity and Environment Parity (Waves 1-3)

Last updated: 2026-12-23 UTC

Numera Core Browser keeps all profile identity derivation, validation, and policy mapping in pure Rust (`core-contracts`, `core-identity`, `core-daemon`, `core-engine-host`, `engine-chromium`, `engine-firefox`) and forwards validated profile settings into thin clean-room C++ hooks in both Chromium (`158.0.8127.88` Linux / `159.0.8154.34` Windows) and Firefox (`161.0` Linux and Windows).

- **v0.4.0 clean-room control-plane coherence (`daijro/camoucat v159.0-beta.52`, `CloakBrowser`, `GoLogin/Orbita`, `Ungoogled-Chromium` research):** `crates/core-identity/src/resolve/` now enforces fail-closed IANA timezone validation (`validate_timezone`), trims and deduplicates `font_allowlist` while preserving CSS generic families (`normalize_font_allowlist`), checks software-renderer WebGL mismatches (`is_software_renderer_name` / `webgl_coherence_warnings`), and flags desktop `touch == true` pointer/hover mismatches (`desktop_touch_pointer_warnings`). Both `device_catalog.rs` and `resolve.rs` were split into modular submodules under 320 lines each.

- **Patch verification status:** All 11 Chromium patches (`0001`-`0011`) apply sequentially at `--fuzz=0` on both Chromium `158.0.8127.88` and `159.0.8154.34`. All 8 Firefox patches (`0001`-`0008`) apply sequentially at `--fuzz=0` on `FIREFOX_161_0_RELEASE`, and Mozilla's `generate_static_pref_list.py` validates the patched `StaticPrefList.yaml` (`numera` group, 22 mirrored worker-safe preferences).
- **Honest capability reporting:** `EngineCapabilities::chromium_default()` and `firefox_default()` advertise only surfaces already verified in live compiled browser binaries. The 11 new Waves 1-3 capability names stay out of the default advertised set until compiled Waves 1-3 Chromium and Firefox binaries pass live `tests/browser-e2e/src/run-e2e.ts` (`pnpm run build && node dist/run-e2e.js`) verification.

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

## Known Technical Limits (Pending Future Waves or Live Binary Builds)

- **Live compiled binary E2E for Waves 1-3:** The Rust workspace tests, contract schemas, and `--fuzz=0` patch series are verified in CI; compiling fresh Chromium `158`/`159` and Firefox `161.0` binaries with all 19 patches and running live `tests/browser-e2e/src/run-e2e.ts` (`pnpm run build && node dist/run-e2e.js`) against them is a manual heavy engine build step.
- **Canvas readback edges:** Chromium `0009` covers 8-bit RGBA/BGRA `getImageData` and `toDataURL` (including `OffscreenCanvasRenderingContext2D.getImageData`); `toBlob`, `OffscreenCanvas.convertToBlob`, and float/F16 canvases pass through unmodified.
- **AudioBuffer scope:** Firefox `0006` perturbs non-silent shared-channel reads (rendered `OfflineAudioContext` buffers); JS-only silent buffers stay untouched.
- **HTTP Client Hints & per-context UA headers:** Chromium `0001` sets JS `NavigatorUAData` parity across windows and workers without rewriting per-request HTTP `Sec-CH-UA-*` or per-context HTTP `User-Agent` headers.
- **Media codec spoofing & SOCKS5 UDP relay:** Custom media codec capability spoofing and full SOCKS5 UDP tunneling (beyond `disable_non_proxied_udp` / ICE proxy isolation) are not implemented.

## Features Intentionally Not Implemented (Excluded Scope)

The following categories from `daijro/camoufox` are explicitly excluded from Numera Core Browser and will not be copied or implemented:

1. **Anti-detection, automation hiding, and CAPTCHA evasion:**
   - `debugger-invisible-to-content` (hiding DevTools/debugger inspection from page scripts)
   - `trusted-automation-events` (forging `isTrusted` on synthetic input events)
   - `shadow-root-bypass` (exposing closed Shadow DOM roots for stealth scraping)
   - `window-setter-seal` and `isolated-world-global-order` (obfuscating automation hooks and global property order)
   - `zz-stock-cost-parity` (timing/cost obfuscation to disguise patched paths)
   - `input-coalescing-parity`, `input-timestamp-tick`, `wheel-native-ticks`, `drag-source-events`, `popup-blocker-parity`, `no-css-animations`, `chromeutil`, `webdriver-bidi-app-name`
   - `playwright/0-playwright` and `playwright/1-leak-fixes` (custom Juggler stealth protocol fork)
   - Humanized mouse movement / CAPTCHA challenge solvers (note: even in Camoufox, mouse humanization lives in external Python driver libraries, not in C++ browser patches).
2. **External host wrappers, virtual displays, and out-of-matrix OS targets:**
   - Python launcher/CLI, GeoIP database auto-downloader, and Camoufox addon manager
   - Virtual display / headless compositor shims (`virtual-display-claimed-screen`, `virtual-display-off-root-not-occluded`, `pointer-lock-offscreen`, `headless-software-webgl`)
   - `macos-sandbox-crash-fix` (macOS is outside Numera's 4-target Windows/Linux 64-bit matrix)
   - Low-level Windows OS emulation patches (`windows-crt-math`, `windows-keyboard`, `native-line-break`, `cpu-vendor-estimates`, `user-agent-app-name`).
3. **Camoufox / LibreWolf / Ghostery fork-specific housekeeping:**
   - `about-pages-parity`, `all-addons-private-mode`, `bundled-remote-settings`, `camoufox-window-module`, `config`, `contentaccessible-parity`, `cross-process-storage`, `disable-extension-newtab`, `ghostery/Disable-Onboarding-Messages`, `librewolf/disable-data-reporting-at-compile-time`, `nimbus-without-normandy`, `process-title-environ-leak`, `push-connect-on-demand`, `rust-vendor-unknown-fallback`, `sessionstore-popup-close-crash`, `windows-exe-manifest`.
