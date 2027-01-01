<p align="center"><img src="assets/branding/logo.svg" alt="Numera Core Browser logo" width="240"></p>

<h1 align="center">Numera Core Browser</h1>

<p align="center">A pure-Rust control plane for isolated Numera Chromium and Numera Firefox sessions across Windows and Linux.</p>

<div align="center">

[![CI status](https://img.shields.io/github/actions/workflow/status/KiaroSama/Numera-Core-Browser/ci.yml?style=flat-square&label=CI)](https://github.com/KiaroSama/Numera-Core-Browser/actions/workflows/ci.yml)
[![Code coverage](https://img.shields.io/endpoint?url=https://kiarosama.github.io/Numera-Core-Browser/badges/coverage.json&style=flat-square)](https://github.com/KiaroSama/Numera-Core-Browser/actions/workflows/ci.yml)
[![Gitleaks secret scan](https://img.shields.io/github/actions/workflow/status/KiaroSama/Numera-Core-Browser/gitleaks.yml?style=flat-square&label=Gitleaks)](https://github.com/KiaroSama/Numera-Core-Browser/actions/workflows/gitleaks.yml)
[![LicenseRef-Noncommercial-Network-ShareAlike-1.0](https://img.shields.io/badge/License-Noncommercial--SA--1.0-475569?style=flat-square)](LICENSE)
[![Latest tag](https://img.shields.io/github/v/tag/KiaroSama/Numera-Core-Browser?style=flat-square&label=Tag&color=0284c7)](#releases-and-tags)
[![Rust 1.101.0](https://img.shields.io/badge/Rust-1.101.0-8b5cf6?style=flat-square)](rust-toolchain.toml)
[![Platform support](https://img.shields.io/badge/Platform-Win%20x64%2Farm64%20%7C%20Linux%20x64%2Farm64-0891b2?style=flat-square)](#platform-support)
[![Install options](https://img.shields.io/badge/Install-MSI%20%7C%20Portable%20%7C%20CLI%20%7C%20DEB-059669?style=flat-square)](#releases-and-tags)
[![NCB-2 protocol](https://img.shields.io/badge/Contract-NCB--2%20%7C%2028%20ops-7e22ce?style=flat-square)](contracts/ncb-2/PROTOCOL.md)
[![MCP server](https://img.shields.io/badge/MCP-35%20synced%20tools-4338ca?style=flat-square)](#three-surface-parity-gui-cli-and-mcp)
[![Repository size](https://img.shields.io/github/repo-size/KiaroSama/Numera-Core-Browser?style=flat-square&color=ca8a04)](#workspace-layout)
[![Supported engines](https://img.shields.io/badge/Engines-Numera%20Chromium%20%7C%20Numera%20Firefox-2563eb?style=flat-square)](#architecture)
[![TypeScript E2E](https://img.shields.io/badge/E2E-TypeScript%20%7C%20Oxlint-0f766e?style=flat-square)](#build-and-test)
[![Pure Rust control plane](https://img.shields.io/badge/Built%20with-Pure%20Rust-ea580c?style=flat-square)](Cargo.toml)
[![Support donations](https://img.shields.io/badge/Support-donations-d04a9a?style=flat-square)](#donate)

</div>

Numera Core Browser is a pure-Rust control plane for isolated Numera Chromium (Chromium) and Numera Firefox (Firefox) sessions. It ships as a **two-binary runtime**: the desktop runtime console (`Numera core Browser`) and the multi-call headless binary (`Numera-Browser-core-cli`), which houses the CLI, stdio MCP server (35 tools), durable NCB-2 daemon (`__daemon`), and per-profile worker (`__engine-host`) while keeping separate OS process isolation.

Profile data for Chromium and Firefox stays strictly separated. Updates use Ed25519-signed TUF `v1.0.37` metadata with automatic lease-safe cleanup, and every surface exposes storage scanning and cache cleanup without touching active profiles or sessions.

## Platform support

Prebuilt releases target four 64-bit platforms: Windows x64, Windows arm64, Linux x64, and Linux arm64. Thirty-two-bit targets and macOS host builds are excluded.

Release packaging runs through pure-Rust `xtask package-windows` and `xtask package-linux` (zero PowerShell or shell packaging scripts). [rust-toolchain.toml](rust-toolchain.toml) pins Rust `1.101.0` with `rustfmt` and `clippy`. Building `apps/core-gui` on Linux requires `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `libssl-dev`, `pkg-config`, and `libxkbcommon-dev`. The headless `Numera-Browser-core-cli` runs without a display server, browser binary, Python, or Node.js.

## Three-surface parity (GUI, CLI, and MCP)

Every non-visual capability ships on all three interfaces at the same time and is locked by an automated parity test (`tests/integration/cli_mcp_gui_parity.rs`):

- **Desktop Runtime Console (`Numera core Browser.exe` / `Numera core Browser`):** An English-only Ink-Violet **Tauri v2 + Next.js 16 (TypeScript static export)** console backed by a pure-Rust `#![forbid(unsafe_code)]` control plane. It features a GoLogin-aligned 38 px custom titlebar, collapsible sidebar (`240 px` expanded or `60 px` icon rail via `Ctrl+B`), seamless rounded workspace panel, bundled `Roboto` (`Light`/`Regular`/`Medium`/`Bold`) + `JetBrains Mono` fonts, persisted text scaling (`85%` to `130%` via titlebar controls or `Ctrl+-`/`Ctrl+=`/`Ctrl+0`), synchronous OS `System` theme detection with persisted Light/Dark choices, zero-flash maximized startup, horizontal Glimm theme sweep, command palette (`Ctrl+K`), async auto-starting managed local daemon with standalone fallback, clickable allowlisted project links, delayed hover tooltips, pill toggle switches, authentic `Numera Chromium` and `Numera Firefox` icons, maximized desktop engine launches (keeping real mobile viewports for Android and iPhone), full macOS/iPhone persona switches, clear `Windows x64 (JS: Win32)` platform labeling, a live status and `v0.9.1` footer, and five views (`Runtime`, `Engines & Updates`, `Storage & Cache`, `Diagnostics`, and `Support & Donate`). Profile management lives in `Numera Browser`.
- **Headless Multi-Call CLI (`Numera-Browser-core-cli.exe` / `Numera-Browser-core-cli`):** Supports all 28 NCB-2 operations plus offline `doctor`, `device {list|inspect}`, `media-inventory`, `donate`, `install {plan|repair|uninstall}`, `cache {inspect|purge}`, and hidden multi-call `__daemon` / `__engine-host` modes with deterministic exit codes (`0, 2, 3, 4, 5, 6, 7`) and clean `--json` stdout.
- **Stdio MCP Server (`Numera-Browser-core-cli mcp`):** Speaks newline-delimited JSON-RPC 2.0 over stdin/stdout (supports both MCP `2026-07-28` `server/discover` and `2025-11-25` `initialize`), exposing 35 sorted tools mapped directly to the shared CLI and daemon handlers. Logs go strictly to stderr and the run log file.

## Architecture

`Numera-Browser-core-cli __daemon` serves all 28 [NCB-2](contracts/ncb-2/PROTOCOL.md) operations over an ACL-restricted Windows named pipe or Unix domain socket. A SQLite WAL journal tracks profile leases, sessions, operations, and update policies. Each active profile runs inside its own isolated `Numera-Browser-core-cli __engine-host` worker process, receiving settings through a private stdin pipe (`--bootstrap-stdin`). Proxy-required sessions route through a worker-owned loopback TCP/SOCKS5 relay (including RFC 1928 `UDP ASSOCIATE`) and fail closed instead of falling back to direct networking.

Identity derivation stays in pure Rust (`core-identity`) across 18 parity surfaces: fail-closed IANA timezone checks, WebGL software-renderer coherence warnings, normalized font allowlists with per-OS cohesive font sets (including emoji fallbacks), desktop pointer/hover checks, HTTP Client Hints, extended WebGL2/audio/codec profiles, battery/network info, `matchMedia`, screen orientation, WebRTC public IP, `ClientRects` noise seed, `system-ui` font, WebAuthn UVPAA, Bluetooth availability, storage quota, bidirectional CRLF/LF `Blob` line-ending parity, headless window frame insets, and telemetry opt-out defaults. Clean-room C++ patch queues for Numera Chromium (`158`/`159`, 27 patches) and Numera Firefox (`161.0`, 28 patches) live under `engines/chromium/patches/` and `engines/firefox/patches/`, with matching multi-resolution app branding and icons (internal CLI/NCB-2/MCP keys stay `chromium` and `firefox`). See [dual-engine parity](docs/dual-engine-parity.md) for coverage and explicit exclusions.

For updates, `core-updater` verifies Ed25519 TUF `v1.0.37` metadata, stages immutable packages, switches pointers atomically, and runs `apply_guarded_update` to remove unleased obsolete packages and stale temp files automatically. `cache.inspect` and `cache.purge` scan only allowlisted cache categories (`staged_old_packages`, `stale_downloads`, `temp_scratch`, `old_logs`, `orphaned_snapshots`), skip symlinks and locked files, and leave active profiles, cookies, credentials, and leased packages untouched.

## Workspace layout

| Path | Purpose |
| --- | --- |
| `apps/core-gui/` | Pure-Rust Tauri v2 desktop host (`Numera core Browser`), IPC bridge (`tauri_commands`, `tauri_dto`), managed daemon lifecycle, and `persona` engine-launch builder |
| `apps/core-web/` | TypeScript + Next.js 16 static-export Ink-Violet UI (`Oxlint` + `@cloudflare/oxlint-config` + `Oxfmt` + `Vitest`) embedded into the Tauri v2 shell |
| `apps/core-uninstaller/` | Pure-Rust Windows `uninstall.exe` (inside the install folder and Control Panel with zero shortcuts) preserving user profiles unless `--purge-data` is selected |
| `crates/core-domain/` | Core domain types, identifiers, and canonical support info |
| `crates/core-contracts/` | 28-operation NCB-2 wire types, duplicate-key-rejecting codec, and JSON schemas |
| `crates/core-identity/` | Split modules for deterministic seed derivation, device catalog, fail-closed timezone/font checks, and drift evidence |
| `crates/core-network/` | Fail-closed proxy policy, zeroized credentials, independent TLS verification, and loopback session relay |
| `crates/core-profiles/` | Exclusive profile registration, path aliasing guards, and lockfiles |
| `crates/core-updater/` | TUF `v1.0.37` verifier, guarded update activation, lease-safe cache scanner/cleaner, and copy-first profile recovery |
| `crates/engine-chromium/` | Sandbox-preserving Chromium adapter, identity/mobile/network policies, and automation descriptors |
| `crates/engine-firefox/` | Independent Firefox adapter, `firefox-v1` isolation, `user.js` prefs, and WebDriver BiDi/Classic descriptors |
| `crates/core-engine-host/` | Library-first per-profile worker (`__engine-host`) with private stdin bootstrap and session-owned proxy relay |
| `crates/core-daemon/` | Library-first NCB-2 daemon (`__daemon`) for all 28 operations with SQLite WAL journal and restart reconciliation |
| `crates/core-client/` | Authenticated Named Pipe / Unix domain socket client shared by GUI, CLI, and MCP |
| `crates/core-cli/` | Multi-call `Numera-Browser-core-cli` (CLI + synced 35-tool stdio MCP + `__daemon` + `__engine-host`) |
| `crates/core-acceptance/` | Cross-crate acceptance and parity test harness |
| `contracts/ncb-2/` | Protocol spec, JSON schemas, conformance bundle, Ink-Violet theme tokens, and wire fixtures |
| `devices/` | Provenance-backed `catalog-v1.json` device preset catalog (8 presets across 5 OS families) |
| `docs/` | Acceptance matrix and report (`docs/acceptance/`), `SIGNING.md`, `dual-engine-parity.md`, `manager-ncb2-integration.md`, `device-compatibility.md`, `media-and-extensions.md`, and ADRs |
| `engines/chromium/` | Pinned Chromium source lock, build configs, Numera Chromium branding icons, and 27 clean-room C++ patches |
| `engines/firefox/` | Pinned Firefox `161.0` source lock, `.mozconfig` files, Numera Firefox branding icons, and 28 clean-room C++ patches |
| `packaging/` | Per-user Windows WiX v4 MSI (`MajorUpgrade Schedule="afterInstallInitialize"`, `NumeraCoreIcon.ico`) and Linux `.desktop` metadata (packaged by pure-Rust `tools/xtask/src/release_package/`) |
| `release/` | Stable channel manifest and JSON schemas for TUF metadata |
| `tests/browser-e2e/` | Strict TypeScript browser E2E suite linted with `Oxlint` (`@cloudflare/oxlint-config`) and formatted with `Oxfmt` |
| `tests/{identity,network,integration,native,performance,security}/` | Cross-context identity, fail-closed proxy, 3-surface parity, GUI/install, raw benchmark, and adversarial boundary suites |
| `tools/xtask/` | Contract, acceptance, packaging, theme, TUF signing/verification, and 800-line ceiling checks |
| `licenses/inventory.json` | Verified license inventory for first-party code, crates, upstream sources, and reference projects |

## Build and test

Check formatting and toolchain alignment from the repository root:

```text
rustup show
cargo fmt --all -- --check
```

The [CI workflow](.github/workflows/ci.yml) runs on Windows x64 and Linux x64, measures workspace coverage with `cargo-llvm-cov` (failing at or below `85%`), publishes the live coverage badge to GitHub Pages, and checks the TypeScript E2E suite:

```text
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --locked -p core-cli --bin Numera-Browser-core-cli
cargo test --workspace --locked
cargo run --locked -p xtask -- contracts-check
cargo run --locked -p core-cli --bin Numera-Browser-core-cli -- --json doctor
```

In `tests/browser-e2e/`:

```text
pnpm install --ignore-scripts
pnpm run lint
pnpm run format:check
pnpm run typecheck
pnpm run build
```

`doctor` reports `ready` when both Chromium and Firefox runtime entrypoints are present, `partial` for one, and `not_ready` for neither. Exit code `0` means the inspection completed; live daemon commands exit `3` if no daemon is listening.

To run the MCP stdio server for agent clients:

```text
Numera-Browser-core-cli mcp
```

To scan or preview cache cleanup:

```text
Numera-Browser-core-cli --json cache inspect
Numera-Browser-core-cli --json cache purge --dry-run
```

## Logging and diagnostics

`Numera-Browser-core-cli` creates a fresh UTF-8 log per run under `logs/` using `Numera-Browser-core-cli_YYYY-MM-DD_HH-mm-ss_UTC.log`, adding a suffix on collisions so earlier logs stay intact. Records carry a UTC timestamp, level (`DEBUG`, `INFO`, `WARNING`, `ERROR`), component, and message. Secrets, tokens, and URL credentials are redacted before writing. With `--json` or `mcp`, stdout remains strictly machine-readable while diagnostics write to stderr and the log file.

## Releases and tags

Tags matching `v*.*.*` trigger [release-acceptance.yml](.github/workflows/release-acceptance.yml) across all four 64-bit targets. Windows releases ship:

- Per-user **MSI installer** (`numera-core-<ver>-windows-<arch>.msi`) with `MajorUpgrade Schedule="afterInstallInitialize"` and modular WiX features (`CoreCliFeature` for headless server install via `ADDLOCAL=CoreCliFeature`, `GuiFeature` for the desktop console), shipping `Numera core Browser.exe`, `Numera-Browser-core-cli.exe`, and `uninstall.exe`
- **Portable ZIP** (`numera-core-<ver>-windows-<arch>-portable.zip`) containing ONLY `Numera core Browser.exe` and `Numera-Browser-core-cli.exe`
- **Standalone agent CLI binary** (`Numera-Browser-core-cli-<ver>-windows-<arch>.exe`)

Linux releases ship `Numera-Browser-core-cli-linux-<arch>.tar.gz`, `numera-core_<ver>_<deb_arch>.deb`, and `NumeraCoreBrowser-<ver>-<arch>.AppImage`.

Tagged releases also attach all four signed compiled engine archives: `numera-chromium-<ver>-windows-x64.zip`, `numera-chromium-<ver>-linux-x86_64.tar.gz`, `numera-firefox-<ver>-windows-x64.zip`, and `numera-firefox-<ver>-linux-x86_64.tar.xz`.

Inside the protected `numera-signing` environment, GitHub Actions signs all three Windows executables and the MSI installer with SHA-256 Authenticode and DigiCert RFC 3161 timestamps, emits detached CMS `.sig` files, `sha256sums.txt`, `publisher.cer`, GitHub build provenance attestations, and monotonic Ed25519 TUF `v1.0.37` metadata. See [docs/SIGNING.md](docs/SIGNING.md) for verification commands and [docs/acceptance/report.md](docs/acceptance/report.md) for verified test and benchmark evidence.

See [Git tags](https://github.com/KiaroSama/Numera-Core-Browser/tags) and [GitHub Releases](https://github.com/KiaroSama/Numera-Core-Browser/releases) for published builds.

## Author

Maintained by [KiaroSama](https://github.com/KiaroSama) (`Kiaro.Sama.Dev@gmail.com`).

## License

Copyright (c) 2026 KiaroSama. Numera Core Browser is source-available under [LicenseRef-Noncommercial-Network-ShareAlike-1.0](LICENSE).

## Donate

If this project helps you, donations are appreciated.

| Currency | Network | Address |
| --- | --- | --- |
| Bitcoin (BTC) | Bitcoin | `bc1qmth5m03pu5hujw5xw5jmywam3jj3sqwqupesdt` |
| USDT, BNB, USDC, etc. | BEP20 | `0x0Bd0BA443a8B9cf15922bf7f0Bb0a4b495fD06Ef` |
| USDT, TRX, USDC, etc. | TRC20 | `TWBA3xFTqgZAeAYMxqo85xWnzvty3DcAhw` |
| Ethereum (ETH) | ERC20 | `0x0Bd0BA443a8B9cf15922bf7f0Bb0a4b495fD06Ef` |
| TON | TON | `UQCN8Umo_OfOWqImZetQsrNStPcmLkMAKajFyiCOhso23NDb` |
| Litecoin (LTC) | LTC | `ltc1qntqnnrunadurnw4cshv3qgspywrueyyeyngwuy` |
| Solana (SOL) | Solana | `7B2wkczUjmkDhETwQuknBL8sUsbuV7nErxc317TmQuwR` |
| Polygon (POL) | Polygon | `0x0Bd0BA443a8B9cf15922bf7f0Bb0a4b495fD06Ef` |
