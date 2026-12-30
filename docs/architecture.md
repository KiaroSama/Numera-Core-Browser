# Numera Core Browser Architecture

Last updated: 2026-12-30 UTC

This document maps the active v0.8.1 architecture of Numera Core Browser. The authoritative greenfield plan is `Numera-Core-Browser-Greenfield-Roadmap-2026-11-28.md` (maintained locally alongside project comments).

## Control-Plane Design (Multi-Call Consolidation)

The control plane is pure Rust (`rust-toolchain.toml` pins Rust `1.101.0`). `core-daemon` and `core-engine-host` are library-first crates compiled into `Numera-Browser-core-cli`, eliminating extra background `.exe` files while preserving separate OS process isolation:

- **`Numera-Browser-core-cli __daemon` (`crates/core-daemon`):** Long-running local service exposing the 28-operation [NCB-2 contract](../contracts/ncb-2/PROTOCOL.md) over an ACL-restricted Windows named pipe or Unix domain socket. It persists profile leases, sessions, operations, and update policies in SQLite WAL.
- **`Numera-Browser-core-cli __engine-host` (`crates/core-engine-host`):** One isolated worker per active profile. It reads validated bootstrap settings from a private stdin pipe (`--bootstrap-stdin`), launches either patched Chromium or patched Firefox, and fails closed through a worker-owned loopback TCP/SOCKS5 relay (with RFC 1928 `UDP ASSOCIATE`) when a proxy is required.
- **`core-identity` (`crates/core-identity`):** Modularized identity derivation and coherence validation (`device_catalog/`, `resolve/`), cached via `OnceLock` with 8 presets across 5 OS families (`windows`, `linux`, `macos`, `android`, `ios`) and 18 parity surfaces including fail-closed IANA timezone checks, cohesive per-OS font and emoji fallback lists, bidirectional CRLF/LF line-break parity, headless window frame insets, and telemetry opt-out defaults.
- **`core-updater` (`crates/core-updater`):** Ed25519-signed TUF `v1.0.37` verification, lease-safe storage scanning and purging (`cache.rs`), and guarded update activation (`apply_guarded_update` in `activate.rs`) that refuses to remove active leases or running sessions.
- **`core-contracts` & `core-client`:** Shared wire framing, JSON schemas, conformance bundle digest, and typed client operations for all 28 NCB-2 operations (including `cache.inspect` and `cache.purge`).

## Three-Surface Parity Rule

Every non-visual capability must exist across all three user and agent surfaces at the same time:

1. **Desktop Runtime Console (`Numera core Browser`):** English-only Ink-Violet `iced 0.14.0` runtime console (`apps/core-gui/`) using `wgpu` with a GoLogin-aligned 48 px custom titlebar (native-quad Minimize glyph), collapsible sidebar (`246 px` / `60 px`, `Ctrl+B`), inset rounded content panel, bundled `Roboto` (`Light`/`Regular`/`Medium`/`Bold`) + `JetBrains Mono` fonts, live persisted font scaling (`85%` to `130%`), synchronous OS `System` theme detection on frame 0, zero-flash maximized startup with smooth `320 ms` open and `220 ms` close fade motion, an exact WGSL port of the 680 ms Glimm silver horizontal theme sweep (Dark to Light right-to-left, Light to Dark left-to-right), async auto-starting managed local `__daemon` with standalone fallback, clickable allowlisted links, selective 550 ms delayed hover tooltips on icon-only controls, pill toggle switches (thumb right when ON), custom Numera Chrome and Numera Firefox icons and display labels, `Windows x64 (JS: Win32)` platform labeling, a live status and `v0.8.1` footer, suppressed Windows console window, and five views (`Runtime` with built-in OS/device simulation, `Engines & Updates`, `Storage & Cache`, `Diagnostics`, and `Support & Donate`). Profile management lives in `Numera Browser`.
2. **Headless Multi-Call CLI (`Numera-Browser-core-cli`):** Standalone binary (`crates/core-cli/`) exposing all 28 NCB-2 operations plus offline `doctor`, `device {list|inspect}`, `media-inventory`, `donate`, `install {plan|repair|uninstall}`, `cache {inspect|purge}`, and hidden `__daemon` / `__engine-host` entrypoints with deterministic exit codes and `--json` stdout.
3. **Stdio MCP Server (`Numera-Browser-core-cli mcp`):** Newline-delimited JSON-RPC 2.0 server supporting MCP `2026-07-28` (`server/discover`) and `2025-11-25` (`initialize`). It publishes 35 sorted tools backed by the same command and daemon handlers used by the CLI and GUI. Logs go strictly to stderr.

Parity is enforced in CI by `tests/integration/cli_mcp_gui_parity.rs`.

## NCB-2 Contract and Storage Guard

v0.4.0 extends NCB-2 from 26 to 28 operations by adding:

- `cache.inspect`: Reports disk usage by category (`temp`, `stale_downloads`, `staged_updates`, `old_versions`, `logs`) plus protected active-lease counts.
- `cache.purge`: Removes selected non-active cache categories with `dry_run` preview support and enforces `PrincipalRole::Admin` for destructive runs. Active profile data, cookies, storage, and leased sessions are never touched.

## Packaging, Signing, and Dual-Engine Isolation

- **Windows:** Per-user WiX v4 MSI (`MajorUpgrade Schedule="afterInstallInitialize"`) with modular `CoreCliFeature` (CLI/MCP/daemon/worker + standalone `uninstall.exe` registered in Control Panel with zero Start Menu/Desktop uninstaller shortcuts, usable headless via `ADDLOCAL=CoreCliFeature`) and `GuiFeature` (`Numera core Browser.exe` + launch shortcut), plus a portable `.zip` (ONLY `Numera core Browser.exe` and `Numera-Browser-core-cli.exe`) and a standalone `Numera-Browser-core-cli-<ver>-windows-<arch>.exe`.
- **Linux:** `.deb`, AppImage, and `Numera-Browser-core-cli-linux-<arch>.tar.gz` for `x86_64` and `aarch64` (consolidated to `Numera core Browser` and `Numera-Browser-core-cli`).
- **Release trust:** GitHub Actions protected `numera-signing` environment applies Authenticode + DigiCert RFC 3161 timestamps, detached CMS `.sig` files, SLSA build provenance, and monotonic Ed25519 TUF `v1.0.37` metadata (`v0.8.1` increments metadata version monotonically past `8`).
- **Pure-Rust packaging:** `tools/xtask/src/release_package/` builds Windows portable ZIP, WiX v4 MSI (`ARPPRODUCTICON=NumeraCoreIcon.ico`), standalone CLI, and Linux `.tar.gz`/`.deb`/AppImage manifests with zero PowerShell or Shell scripts committed to the repository.
- **Cloud Spot builds:** Heavy engine builds follow the pure-Rust policy model in `tools/xtask/src/gcp_runner.rs` (4-layer 5-hour self-destruct TTL; see [gcp-spot-runner.md](gcp-spot-runner.md)). Local operator scripts stay outside Git.
- **E2E harness:** `tests/browser-e2e/` is strict TypeScript (`src/{daemon-client,fixture-server,probes,run-e2e}.ts`, all `<500L`) checked by `Oxlint` (`@cloudflare/oxlint-config`), `Oxfmt`, and `tsc`.
- **Browser engines:** Source-built patched Numera Chrome (`158` Linux / `159` Windows, 27 patches) and Numera Firefox (`161.0` Linux and Windows, 28 patches) run with strictly separated profile directories. See [dual-engine-parity.md](dual-engine-parity.md) for patch coverage and excluded anti-detection features.
