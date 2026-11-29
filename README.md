# Numera Core Browser

<div align="center">

<img src="assets/branding/logo.svg" width="240" alt="Numera Core Browser logo" />

[![CI status](https://img.shields.io/github/actions/workflow/status/KiaroSama/Numera-Core-Browser/ci.yml?style=flat-square&color=15803d)](.github/workflows/ci.yml)
[![Gitleaks status](https://img.shields.io/github/actions/workflow/status/KiaroSama/Numera-Core-Browser/gitleaks.yml?style=flat-square&color=be123c)](.github/workflows/gitleaks.yml)
[![LicenseRef-Noncommercial-Network-ShareAlike-1.0](https://img.shields.io/badge/License-LicenseRef--Noncommercial--Network--ShareAlike--1.0-475569)](LICENSE)
[![Latest tag](https://img.shields.io/github/v/tag/KiaroSama/Numera-Core-Browser?style=flat-square&color=b45309)](#releases-and-tags)
[![Latest release](https://img.shields.io/github/v/release/KiaroSama/Numera-Core-Browser?style=flat-square&color=4338ca)](https://github.com/KiaroSama/Numera-Core-Browser/releases)
[![NCB-2 revision 1](https://img.shields.io/badge/Contract-NCB--2%20rev%201-7e22ce)](contracts/ncb-2/PROTOCOL.md)
[![Rust 1.100.1](https://img.shields.io/badge/Rust-1.100.1-8b5cf6)](rust-toolchain.toml)
[![Platform support](https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20Linux%20x64-0891b2)](#platform-support)
[![Planned engines](https://img.shields.io/badge/Planned%20engines-Chromium%20%7C%20Firefox-2563eb)](#architecture)
[![Repository size](https://img.shields.io/github/repo-size/KiaroSama/Numera-Core-Browser?style=flat-square&color=ca8a04)](#workspace-layout)
[![Logging and security](https://img.shields.io/badge/Logging%20%26%20Security-Secret--Redacted%20UTC-0f766e)](#logging-and-diagnostics)
[![Pure Rust control plane](https://img.shields.io/badge/Built%20with-Pure%20Rust%20Control%20Plane-ea580c)](Cargo.toml)
[![Support donations](https://img.shields.io/badge/Support-donations-d04a9a)](#donate)

</div>

Numera Core Browser is a Rust workspace for running browser sessions standalone or on behalf of Numera Browser Manager. Phases G01 through G11 implement the NCB-2 contract and checksummed conformance bundle, the headless `numera-core` CLI and standalone component installer (`install`, `repair`, `uninstall`, `media-inventory`), pinned Chromium and Firefox `161.0` source build manifests and preflight tooling, exclusive profile locking, per-profile `numera-core-engine-host` workers, a SQLite-journaled local daemon (`numera-core-daemon`) with principal role isolation and an authenticated loopback automation broker, the typed `core-client` transport, deterministic per-profile identity derivation and truthful GPU reporting (`core-identity`), fail-closed proxy policy and zeroized credentials with a loopback session relay (`core-network`), independent `engine-chromium` and `engine-firefox` adapters with format isolation (`chromium-v1` vs `firefox-v1`), the provenance-backed `devices/catalog-v1.json` mobile simulation catalog (`docs/device-compatibility.md`), the TUF `v1.0.37` Ed25519 verified updater (`core-updater`) with root rotation, copy-first native profile upgrades, and 6-hour upstream release observation (`.github/workflows/upstream-watch.yml`), the pure-Rust `iced 0.14.0` launcher (`apps/core-gui`) aligned with the Numera Browser Ink-Violet dark and light theme tokens (`contracts/ncb-2/theme-tokens-v1.json`), Windows PE logo embedding (`embed-resource 3.0.12`), the pure-Rust Windows `uninstall.exe` (`apps/core-uninstaller`), Windows WiX MSI and Linux `.deb`/AppImage packaging (`packaging/`), the release acceptance matrix and report (`docs/acceptance/`), raw benchmark workloads (`tests/performance/workloads.json`), adversarial security boundary tests (`tests/security/adversarial.rs`), the Manager integration guide (`docs/manager-integration.md`), and the GitHub Actions release and protected `numera-signing` workflow (`.github/workflows/release-acceptance.yml`). Compiled Chromium and Firefox browser binaries and signed releases remain pending execution of the upstream source-build workflows and provisioning of `numera-signing` credentials.

## Platform support

The workspace targets Windows x64 and Linux x64. Use PowerShell 7 (`pwsh`) on Windows or a POSIX shell on Linux. Install Rust through `rustup`; [the toolchain file](rust-toolchain.toml) pins Rust 1.100.1 with `rustfmt` and `clippy`. Linux builds of `apps/core-gui` require `libxkbcommon-dev`. Headless `core-cli` has zero GUI or display dependencies and runs without a display server, an installed browser, Python, or Node.js.

## Architecture

[NCB-2](contracts/ncb-2/PROTOCOL.md) is the versioned interface between the runtime and its clients. The Rust control plane separates domain types, wire validation, identity derivation and versioned device resolution, fail-closed proxy networking, exclusive profile leases, TUF `v1.0.37` verified updates and copy-first profile recovery, independent Chromium and Firefox adapters, the SQLite WAL daemon, detached per-profile engine-host workers, the local IPC client, the headless CLI and installer, the pure-Rust `numera-core-gui` launcher, `uninstall.exe`, and release acceptance/benchmark tooling (`xtask`).

## Workspace layout

| Path | Purpose |
| --- | --- |
| `apps/core-gui/` | Pure-Rust `iced 0.14.0` launcher (`numera-core-gui`) with Ink-Violet dark and light themes isolated from website identity |
| `apps/core-uninstaller/` | Pure-Rust Windows `uninstall.exe` preserving user profile data unless `--purge-data` is selected |
| `crates/core-domain/` | Domain types and validation |
| `crates/core-contracts/` | NCB-2 wire types and codec |
| `crates/core-identity/` | Deterministic profile identity derivation, versioned device catalog resolution, geometry/GPU validation, and drift evidence |
| `crates/core-network/` | Fail-closed proxy policy, zeroized credentials, independent proxy TLS verification, and loopback session relay |
| `crates/core-profiles/` | Exclusive profile registration, path aliasing checks, and writer lockfiles |
| `crates/core-updater/` | TUF `v1.0.37` Ed25519 update verification, root rotation, immutable staging, lease-protected GC, and copy-first profile recovery |
| `crates/engine-chromium/` | Sandbox-preserving Chromium launch adapter, identity/mobile/network policies, and automation descriptors |
| `crates/engine-firefox/` | Independent Firefox launch adapter, `firefox-v1` isolation, `user.js` identity/mobile/proxy prefs, and WebDriver BiDi/Classic descriptors |
| `crates/core-engine-host/` | Detached per-profile `numera-core-engine-host` worker binary |
| `crates/core-daemon/` | Transactional SQLite WAL journal, persisted profile identity seeds, restart reconciliation, and local IPC daemon |
| `crates/core-client/` | Authenticated Named Pipe / Unix domain socket NCB-2 client |
| `crates/core-cli/` | Headless `numera-core` CLI, standalone installer/repair/uninstall, daemon commands, and diagnostics |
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

`doctor` checks the CLI and reports engine status separately. An exit code of `0` does not mean Chromium or Firefox is installed. Live session operations talk to `numera-core-daemon` over a local Named Pipe or Unix domain socket using an authenticated token; without a running daemon, the CLI exits `3`. GitHub Actions is the build route for release binaries and browser engines. Do not run heavy or release builds locally.

## Logging and diagnostics

The CLI writes a new UTF-8 file per run under `logs/`, relative to the project or launcher, using `numera-core_YYYY-MM-DD_HH-mm-ss_UTC.log`. It adds a suffix on collisions so an existing file is never overwritten. If the file cannot be opened, diagnostics fall back to stderr. With `--json`, stdout contains only the command response.

Each record has a UTC timestamp, a level (`DEBUG`, `INFO`, `WARNING`, or `ERROR`), a component, and a message. Add `--verbose` for debug diagnostics or `--log-dir <path>` to choose a different log directory. The CLI redacts secrets, including tokens and credentials in URLs, before writing diagnostics. Logs are local files. Keep only the runs you need and review a log before attaching it to a support request.

<a name="releases-and-tags"></a>

## Releases & Tags

See [Git tags](https://github.com/KiaroSama/Numera-Core-Browser/tags) for versioned source, [GitHub Releases](https://github.com/KiaroSama/Numera-Core-Browser/releases) for published archives, and [docs/acceptance/report.md](docs/acceptance/report.md) for current verification and signing status. Compiled Chromium and Firefox browser binaries and signed installers require running the upstream build workflows and provisioning the protected `numera-signing` GitHub environment.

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
