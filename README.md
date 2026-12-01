# Numera Core Browser

<div align="center">

<img src="assets/branding/logo.svg" width="240" alt="Numera Core Browser logo" />

[![CI status](https://img.shields.io/github/actions/workflow/status/KiaroSama/Numera-Core-Browser/ci.yml?style=flat-square&label=CI&color=15803d)](.github/workflows/ci.yml)
[![Gitleaks secret scan](https://img.shields.io/github/actions/workflow/status/KiaroSama/Numera-Core-Browser/gitleaks.yml?style=flat-square&label=Gitleaks&color=be123c)](.github/workflows/gitleaks.yml)
[![Release Acceptance](https://img.shields.io/github/actions/workflow/status/KiaroSama/Numera-Core-Browser/release-acceptance.yml?style=flat-square&label=Release%20Acceptance&color=0369a1)](.github/workflows/release-acceptance.yml)
[![LicenseRef-Noncommercial-Network-ShareAlike-1.0](https://img.shields.io/badge/License-LicenseRef--Noncommercial--Network--ShareAlike--1.0-475569?style=flat-square)](LICENSE)
[![Latest tag](https://img.shields.io/github/v/tag/KiaroSama/Numera-Core-Browser?style=flat-square&label=Tag&color=0284c7)](#releases-and-tags)
[![Workspace tests](https://img.shields.io/badge/Tests-16%20crates%20%7C%20Windows%20%26%20Linux-4338ca?style=flat-square)](#build-and-test)
[![Rust 1.100.1](https://img.shields.io/badge/Rust-1.100.1-8b5cf6?style=flat-square)](rust-toolchain.toml)
[![Platform support](https://img.shields.io/badge/Platform-Windows%20x64%2Farm64%20%7C%20Linux%20x64%2Farm64-0891b2?style=flat-square)](#platform-support)
[![Install options](https://img.shields.io/badge/Install-MSI%20%7C%20DEB%20%7C%20CLI-059669?style=flat-square)](#releases-and-tags)
[![NCB-2 revision 1](https://img.shields.io/badge/Contract-NCB--2%20rev%201-7e22ce?style=flat-square)](contracts/ncb-2/PROTOCOL.md)
[![Repository size](https://img.shields.io/github/repo-size/KiaroSama/Numera-Core-Browser?style=flat-square&color=ca8a04)](#workspace-layout)
[![Supported engines](https://img.shields.io/badge/Engines-Chromium%20%7C%20Firefox-2563eb?style=flat-square)](#architecture)
[![Logging and security](https://img.shields.io/badge/Logging%20%26%20Security-Secret--Redacted%20UTC-0f766e?style=flat-square)](#logging-and-diagnostics)
[![Pure Rust control plane](https://img.shields.io/badge/Built%20with-Pure%20Rust-ea580c?style=flat-square)](Cargo.toml)
[![Support donations](https://img.shields.io/badge/Support-donations-d04a9a?style=flat-square)](#donate)

</div>

Numera Core Browser is a Rust control plane for Chromium and Firefox sessions. Phases G01 through G12 cover the NCB-2 contract, the local daemon and per-profile workers, and two standalone clients: the headless `numera-core` CLI and the `numera-core-gui` desktop launcher. The project keeps Chromium and Firefox profile data separate. It includes a signature-verified updater, native packaging scripts, and a device catalog for desktop-based mobile simulation.

## Platform support

The control-plane release matrix covers Windows x64 (`windows-x64`), Windows arm64 (`windows-arm64`), Linux x64 (`linux-x64`), and Linux arm64 (`linux-arm64`). All four targets are 64-bit. The matrix excludes 32-bit systems and macOS.

Use PowerShell 7 (`pwsh`) on Windows or a POSIX shell on Linux. Install Rust through `rustup`; [the toolchain file](rust-toolchain.toml) pins Rust 1.100.1 with `rustfmt` and `clippy`. Linux builds of `apps/core-gui` require `libxkbcommon-dev`. The headless `core-cli` runs without a display server, an installed browser, Python, or Node.js.

## Architecture

`numera-core-daemon` handles all 26 [NCB-2](contracts/ncb-2/PROTOCOL.md) operations over an authenticated Windows named pipe or Unix domain socket. The daemon uses a SQLite WAL journal to track profile leases, sessions, and update policy. It starts one `numera-core-engine-host` worker per profile with `--chromium-exe` or `--firefox-exe`. With `--bootstrap-stdin`, the daemon sends session settings through a private stdin pipe. For sessions that require a proxy, the worker owns a loopback relay and does not fall back to a direct connection.

The engine adapters keep `chromium-v1` and `firefox-v1` profile data separate. The [device catalog](docs/device-compatibility.md) supports Android simulation and testing-only iPhone-like presets on desktop. Those presets do not run Safari or WebKit.

`numera-core-gui` uses `GuiRuntime` to call the daemon through the same `core-client` library as the CLI. It can refresh profiles and sessions, launch or stop sessions, manage updates, and export diagnostics. If the launcher cannot connect, it reports that state and does not run daemon actions.

## Workspace layout

| Path | Purpose |
| --- | --- |
| `apps/core-gui/` | `iced 0.14.0` desktop launcher with live daemon actions and Ink-Violet light and dark themes |
| `apps/core-uninstaller/` | Pure-Rust Windows `uninstall.exe` preserving user profile data unless `--purge-data` is selected |
| `crates/core-domain/` | Domain types and validation |
| `crates/core-contracts/` | NCB-2 wire types and codec |
| `crates/core-identity/` | Deterministic profile identity derivation, versioned device catalog resolution, geometry/GPU validation, and drift evidence |
| `crates/core-network/` | Fail-closed proxy policy, zeroized credentials, independent proxy TLS verification, and loopback session relay |
| `crates/core-profiles/` | Exclusive profile registration, path aliasing checks, and writer lockfiles |
| `crates/core-updater/` | TUF `v1.0.37` Ed25519 update verification, root rotation, immutable staging, lease-protected GC, and copy-first profile recovery |
| `crates/engine-chromium/` | Sandbox-preserving Chromium launch adapter, identity/mobile/network policies, and automation descriptors |
| `crates/engine-firefox/` | Independent Firefox launch adapter, `firefox-v1` isolation, `user.js` identity/mobile/proxy prefs, and WebDriver BiDi/Classic descriptors |
| `crates/core-engine-host/` | Per-profile Chromium or Firefox worker with private stdin bootstrap and a session-owned proxy relay |
| `crates/core-daemon/` | Local daemon for all 26 NCB-2 operations, with a SQLite WAL journal, persisted profile identity seeds, and restart reconciliation |
| `crates/core-client/` | NCB-2 client for authenticated Windows named pipes and Unix domain sockets |
| `crates/core-cli/` | Headless `numera-core` CLI for daemon commands, component installation and repair, and runtime diagnostics |
| `crates/core-acceptance/` | Cross-crate acceptance tests |
| `contracts/ncb-2/` | Protocol, schemas, conformance bundle, Ink-Violet theme tokens, and wire fixtures |
| `devices/` | Provenance-backed `catalog-v1.json` device preset catalog |
| `docs/` | Acceptance matrix and report (`docs/acceptance/`), `manager-integration.md`, `device-compatibility.md`, `media-and-extensions.md`, and ADRs |
| `engines/chromium/` | Pinned Chromium source lock, Windows/Linux GN configs, and patch inventories |
| `engines/firefox/` | Pinned Firefox `161.0` source lock, Windows/Linux `.mozconfig` files, and patch series |
| `packaging/` | Per-user Windows WiX MSI (`packaging/windows/`) and Linux `.deb`/AppImage/headless tarball scripts (`packaging/linux/`) |
| `release/` | Stable channel manifest and Draft 2020-12 schemas for TUF metadata and channel promotion |
| `tests/identity/` | Cross-context identity consistency, relaunch persistence, profile isolation, and mobile emulation suites |
| `tests/network/` | Fail-closed proxy routing, independent TLS certificate failure, IPv6/remote DNS, and log-redaction suites |
| `tests/integration/` | Manager-Core handshake, automation broker, and role isolation tests |
| `tests/native/` | Native Chromium, Firefox, Ink-Violet GUI, and portable/read-only installation acceptance suites |
| `tests/performance/` | Raw benchmark workload definitions (`workloads.json`) |
| `tests/security/` | Adversarial parser, IPC auth, manifest, secret redaction, crash-recovery, and update boundary tests |
| `tools/xtask/` | Contract, acceptance, benchmark, packaging, theme, Firefox/Chromium manifest, preflight, and checkpoint tooling |
| `licenses/inventory.json` | First-party license, direct dependencies, upstream sources, and reference projects |

## Build and test

From the checkout root, check the toolchain and formatting:

```text
rustup show
cargo fmt --all -- --check
```

The [CI workflow](.github/workflows/ci.yml) runs these checks on Windows x64 and Linux x64:

```text
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --locked -p core-engine-host --bin numera-core-engine-host
cargo test --workspace --locked
cargo run --locked -p xtask -- contracts-check
```

For a lightweight CLI smoke test:

```text
cargo run --locked -p core-cli -- doctor
cargo run --locked -p core-cli -- --json doctor
```

`doctor` checks `NUMERA_CORE_CHROMIUM_EXE` and `NUMERA_CORE_FIREFOX_EXE` for explicit runtime paths. Without an override, it checks the corresponding `engines/chromium/runtime/` or `engines/firefox/runtime/` directory next to `numera-core`. It reports `ready` when both entrypoints are present, `partial` for one, and `not_ready` for neither. An exit code of `0` means the inspection finished. It does not confirm that a browser can launch or that its files came from an upstream build. Live session commands require a running daemon; if the daemon is unavailable, the CLI exits `3`. GitHub Actions is the build route for release binaries.

## Logging and diagnostics

The CLI writes a new UTF-8 file per run under `logs/`, relative to the project or launcher, using `numera-core_YYYY-MM-DD_HH-mm-ss_UTC.log`. It adds a suffix on collisions so an existing file is never overwritten. If the file cannot be opened, diagnostics fall back to stderr. With `--json`, stdout contains only the command response.

Each record has a UTC timestamp, a level (`DEBUG`, `INFO`, `WARNING`, or `ERROR`), a component, and a message. Add `--verbose` for debug diagnostics or `--log-dir <path>` to choose a different log directory. The CLI redacts secrets, including tokens and credentials in URLs, before writing diagnostics. Logs are local files. Keep only the runs you need and review a log before attaching it to a support request.

## Releases and tags

Tags matching `v*.*.*` trigger the [release workflow](.github/workflows/release-acceptance.yml) for all four [control-plane targets](#platform-support). GitHub Actions builds `numera-core`, `numera-core-daemon`, `numera-core-engine-host`, `numera-core-gui`, and Windows `uninstall.exe`. Windows packages come as MSI and ZIP files; Linux packages come as DEB files and CLI tarballs.

In the protected `numera-signing` environment, GitHub Actions signs the Windows executables and MSI installers for both architectures with SHA-256 Authenticode and DigiCert RFC 3161 timestamps. The release workflow verifies signatures before publishing and produces detached CMS `.sig` files, `sha256sums.txt`, `publisher.cer`, `publisher.json`, and GitHub build provenance attestations.

The signing job also produces Ed25519-signed TUF `v1.0.37` repository metadata: `tuf-root.json`, `tuf-targets.json`, `tuf-snapshot.json`, and `tuf-timestamp.json`. Verify it with `xtask tuf-verify` and the tracked trust root at [docs/signing/tuf-root.json](docs/signing/tuf-root.json). The [signing guide](docs/SIGNING.md) covers both package signatures and TUF verification.

The [Chromium source workflow](.github/workflows/chromium-source.yml) uses `acquire-and-verify` to check SHA-256 and SHA-512 for Chromium `159.0.8154.34` on Windows and `158.0.8127.88` on Linux. The [Firefox source workflow](.github/workflows/firefox-source.yml) uses `source_verify` to check both digests for Firefox `161.0` on Windows and Linux. The source workflows check the [Chromium](engines/chromium/patches/) and [Firefox](engines/firefox/patches/) C++ anti-fingerprint patch series against the pinned upstream source before compilation.

The [browser E2E workflow](.github/workflows/browser-e2e.yml) is for live browser automation and raw benchmarks against matched upstream binaries. See the [acceptance report](docs/acceptance/report.md) for the latest verified status of the release, patch checks, compiled engines, automation, and benchmarks. A verified source archive does not mean an engine binary has shipped.

See [Git tags](https://github.com/KiaroSama/Numera-Core-Browser/tags) for versioned source and [GitHub Releases](https://github.com/KiaroSama/Numera-Core-Browser/releases) for published packages.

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
