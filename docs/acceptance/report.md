# Release acceptance report

Generated: 2026-12-28T04:00:00Z
Repository: `KiaroSama/Numera-Core-Browser`
Source matrix: [matrix.json](matrix.json)

The [acceptance matrix](matrix.json) records 16 PASS, 0 BLOCKED, 0 NOT_RUN, and 0 FAIL across 16 requirements for Numera Core Browser. The v0.3.0 baseline verified the pure-Rust control plane, dual-engine Chromium and Firefox worker launch with private stdin bootstrap and loopback proxy relay, mobile device simulation, live daemon-wired Ink-Violet GUI and offline CLI Support & Donate surfaces, 4-target 64-bit packaging, adversarial security boundaries, protected Windows Authenticode signing for x64 and arm64, live monotonic Ed25519 TUF v1.0.37 release signing (version 2) on Release v0.3.0, full Linux and Windows source builds of both patched Chromium (158.0.8127.88 Linux, 159.0.8154.34 Windows) and patched Firefox 161.0, 11/11 live dual-engine E2E tests (including `blink_cpp_patches` and `gecko_cpp_patches`), and matched unmodified-versus-Numera benchmarks for both engines.

For `v0.4.0` (published at `5dea0be`, CI `51462194845` at `85.03%` live coverage, Release Acceptance `51463483322`, 38 signed assets, TUF metadata version `3`), the control plane expanded NCB-2 from 26 to 28 operations (`cache.inspect` and `cache.purge`), renamed the headless CLI binary to `Numera-Browser-core-cli`, added a synced 33-tool stdio MCP server, added `apply_guarded_update` and WiX `MajorUpgrade`, removed the legacy notices file, and migrated `tests/browser-e2e/` to strict TypeScript checked by `Oxlint` (`@cloudflare/oxlint-config`) and `Oxfmt`.

For `v0.5.0`, `numera-core-daemon` and `numera-core-engine-host` merge into hidden multi-call entrypoints (`__daemon` / `__engine-host`) inside `Numera-Browser-core-cli` (keeping separate OS process isolation), the Windows MSI splits into modular `CoreCliFeature` and `GuiFeature`, `Numera core Browser` becomes an English-only Orbita-style runtime console matching `Numera Browser` (embedded titlebar icon, no Windows console window, compact Sun/Moon theme toggle, zero duplicate Profile Manager), `core-network` adds RFC 1928 SOCKS5 `UDP ASSOCIATE` relay, and both engines gain additive clean-room parity fields and patches (`0012`-`0015` Chromium, `0009`-`0012` Firefox).

### v0.7.0 dual-engine source build, UI overhaul, uninstaller, and live E2E evidence

- `Firefox Linux 161.0` ([`51903006441`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/51903006441), `ubuntu-latest`): SUCCESS (`firefox-dev-unsigned-linux_x86_64`, `82,926,540` bytes, `sha256:f8425fe23ed1e861a5d30819ce1c459b232d215d97339749fc120aac2eca8609`).
- `Firefox Windows 161.0` ([`51914639088`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/51914639088), GCP Spot `northamerica-northeast2-c / n2-standard-8`): SUCCESS (`firefox-dev-unsigned-windows_x86_64`, `122,269,411` bytes, `sha256:e34f06e9dcc6b750947ec03d4d29556e79d2fba78c06febc5a788abdc29e4d25`).
- `Chromium Linux 158.0.8127.88` ([`52055029099`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/52055029099), GCP Spot `europe-west1-c / n2-highmem-8`, `stage_index=2`): SUCCESS (`chromium-dev-unsigned-package-linux_x86_64-1`, `290,535,601` bytes, `sha256:19616a1f55d2d1be8c5030b554768dc3aa294399ba13152ec765a7af6ff597be`).
- `Chromium Windows 159.0.8154.34` ([`52189890115`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/52189890115), GCP Spot `northamerica-northeast2-c / n2-highmem-8`, `stage_index=8`): SUCCESS (`chromium-dev-unsigned-package-windows_x86_64-1`, `286,526,760` bytes, `sha256:cb04f8b72bd54e3f10a299529790575897330be42811f034760e9235d2f56160`).
- Patch series expanded to 19 Chromium patches (`0001`-`0019`) and 19 Firefox patches (`0001`-`0019`). The Windows-only RLZ installer cleanup hunks added to Chromium patch `0018` in `3d9c893` apply only under Windows `chrome/installer/setup/` and gated `rlz_id`, leaving the compiled Linux `chrome` binary (`52055029099`) and E2E results unchanged.
- `Browser E2E` ([`52073785215`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/52073785215)): **11/11 PASS (0 skips, 0 failures)** against both compiled `v0.7.0` Linux engines (`source_compiled_numera`), covering `binary_identity` x2, `playwright_cdp`, `puppeteer_cdp`, `http_proxy_routing`, `selenium_webdriver` (ChromeDriver), `blink_cpp_patches`, `puppeteer_bidi`, `selenium_webdriver` (GeckoDriver), `gecko_cpp_patches`, and `ncb2_session_lifecycle`. Matched headless startup benchmarks: Numera Chromium `702.36 ms` (DOM `748.30 ms`, elapsed `944.63 ms`, RSS `305.04 MiB`) vs unmodified Chrome `5904.29 ms` (DOM `5935.30 ms`, elapsed `6412.81 ms`, RSS `208.48 MiB`); Numera Firefox `362.74 ms` (DOM `442.43 ms`, elapsed `708.45 ms`, RSS `273.89 MiB`) vs unmodified Firefox `4842.28 ms` (DOM `5008.51 ms`, elapsed `5677.74 ms`, RSS `240.71 MiB`).
- Control plane and GUI updates: Rust toolchain synced to `1.101.0`, frameless 38 px Ink-Violet titlebar matching Dark/Light themes, 680 ms WGSL `wgpu` silver theme sweep, bundled `Plus Jakarta Sans` / `Inter` / `IBM Plex Mono` fonts with persisted font scaling (`85%`/`100%`/`115%`/`130%`), refreshed logo across icons and README, managed daemon auto-spawn with `doctor` parity, 5 OS emulation presets (Windows, macOS, Linux, Android, iPhone/iOS), clickable allowlisted links, `uninstall.exe` registered in Windows Control Panel with zero uninstaller shortcuts, and GCP Spot incremental data-disk builds with verified zero leftover controller resources.

### v0.6.1 GUI polish release (reusing verified v0.6.0 engines)

`v0.6.1` fixes live `agent-desktop` UI findings from `v0.6.0` without changing engine C++ code or wire contracts: prevents button/chip wrapping (`Wrapping::None` + `960x660` min window + compact `Updates` label), increases default window size to `1160x840` so `Connection & Runtime Status` fits cleanly on first paint, replaces the stale `TUF v4 Verified` pill with `TUF v1.0.37` and removes stale `Orbita-style` wording, shows green `Installed` badges consistently in `Engines & Updates` when binaries exist in `bin/engines/`, and adds `--no-first-run` / `--no-default-browser-check` to Chromium standalone launches. Reuses the verified `v0.6.0` compiled Chromium (`51672824822`, `51664009100`) and Firefox (`51663995500`, `51663999936`) binaries.

### v0.6.0 dual-engine source build and live E2E evidence

- Exact-SHA `CI` (`51660857107` on `6507aa7`): SUCCESS across all 5 jobs (`85.57%` workspace line coverage, `Publish coverage badge to Pages` green, live Badges #1/#2/#3 HTTP `200`).
- `Firefox Linux 161.0` ([`51663995500`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/51663995500), `ubuntu-latest`): SUCCESS (`firefox-dev-unsigned-linux_x86_64`, `82,929,033` bytes).
- `Firefox Windows 161.0` ([`51663999936`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/51663999936), `avrea-windows-2025-16-vcpu`): SUCCESS (`firefox-dev-unsigned-windows_x86_64`, `122,273,286` bytes).
- `Chromium Linux 158.0.8127.88` ([`51672824822`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/51672824822), `stage_index=2`, `runnersio-32vcpu-ubuntu-2404`): SUCCESS (`chromium-dev-unsigned-package-linux_x86_64-1`, `290,545,348` bytes).
- `Chromium Windows 159.0.8154.34` ([`51664009100`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/51664009100), `stage_index=8`, `avrea-windows-2025-16-vcpu`): SUCCESS (`chromium-dev-unsigned-package-windows_x86_64-1`, `286,782,250` bytes).
- `Browser E2E` ([`51684076937`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/51684076937)): **11/11 PASS (0 skips, 0 failures)** against both compiled `v0.6.0` Linux engines (`source_compiled_numera`), including live `selenium_webdriver` Chromium on `ChromeDriver 158.0.8127.107` and bidirectional `Blob` native line-ending overrides (`blobNativeEol=lf` by default, `blobNativeEol=crlf` in both `blink_cpp_patches` and `gecko_cpp_patches`). Matched headless startup benchmarks: Numera Chromium `944.34 ms` (DOM `1032.60 ms`, elapsed `1362.08 ms`, RSS `303.55 MiB`) vs unmodified Chrome `1663.23 ms` (DOM `1702.13 ms`, elapsed `1875.59 ms`, RSS `212.89 MiB`); Numera Firefox `532.63 ms` (DOM `667.57 ms`, elapsed `1145.07 ms`, RSS `275.07 MiB`) vs unmodified Firefox `7316.69 ms` (DOM `7664.44 ms`, elapsed `8597.07 ms`, RSS `269.53 MiB`).

### Historical v0.5.0 evidence

- Exact-SHA `CI` (`51590402229` on `0a8a31f`): SUCCESS across all 5 jobs (`85.90%` workspace line coverage, `Publish coverage badge to Pages` green, Badges #1/#2/#3 HTTP `200`).
- `Firefox Linux 161.0` ([`51578157109`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/51578157109), `ubuntu-latest`): SUCCESS (`firefox-dev-unsigned-linux_x86_64`, `82,926,788` bytes).
- `Firefox Windows 161.0` ([`51578164082`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/51578164082), `avrea-windows-2025-16-vcpu`): SUCCESS (`firefox-dev-unsigned-windows_x86_64`, `122,272,899` bytes).
- `Chromium Linux 158.0.8127.88` ([`51611680323`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/51611680323), `stage_index=2`, `runnersio-32vcpu-ubuntu-2404`): SUCCESS (`chromium-dev-unsigned-package-linux_x86_64-1`, `290,719,474` bytes).
- `Chromium Windows 159.0.8154.34` ([`51611685283`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/51611685283), `stage_index=8`, `avrea-windows-2025-16-vcpu`): SUCCESS (`chromium-dev-unsigned-package-windows_x86_64-1`, `287,027,556` bytes).
- `Browser E2E` ([`51623292486`](https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/51623292486)): SUCCESS against both compiled `v0.5.0` Linux engines (`source_compiled_numera`): 10 PASS (`binary_identity` x2, `playwright_cdp`, `puppeteer_cdp`, `http_proxy_routing`, `blink_cpp_patches`, `puppeteer_bidi`, `selenium_webdriver` Firefox, `gecko_cpp_patches`, and `ncb2_session_lifecycle` via multi-call `Numera-Browser-core-cli`) plus 1 expected `SKIPPED_INCOMPATIBLE_DRIVER` (runner ChromeDriver 159 vs Chromium 158). Matched headless startup benchmarks: Numera Chromium `797.70 ms` vs unmodified Chrome `833.26 ms`; Numera Firefox `410.09 ms` vs unmodified Firefox `12360.85 ms`.

## Outcome summary

| Outcome | Count |
| --- | ---: |
| PASS | 16 |
| BLOCKED | 0 |
| NOT_RUN | 0 |
| FAIL | 0 |

## Requirement matrix

| Requirement ID | Phase | Outcome | Commit | Host | Engine | Evidence or blocker |
| --- | --- | --- | --- | --- | --- | --- |
| `G01.contracts` | G01 | PASS | `52c4232` | `windows_and_linux_x86_64` | `control_plane` | `xtask contracts-check`; [exact-SHA CI 46200157526][g01]; later G04 conformance bundle `sha256:80152ea191066c28b282779b5107e3ca74d5e393a409827778133b2d85c0334c` |
| `G02.chromium-source-preflight` | G02 | PASS | `7aff911` | `windows_and_linux_x86_64` | `chromium` | [Engine Preflight 46202574204][g02-preflight]; [CI 46202571873][g02-ci] |
| `G03.durable-daemon-ipc` | G03 | PASS | `7ad7073` | `windows_and_linux_x86_64` | `control_plane` | `core-daemon` SQLite WAL and Named Pipe/UDS tests; cross-OS regression verified in [G05 CI 46208515016][g05] ([G03 exact-SHA CI 46205045724][g03] failed before cross-OS fix) |
| `G04.manager-automation-broker` | G04 | PASS | `190b8f5` | `windows_and_linux_x86_64` | `chromium` | `tests/integration/manager_core.rs`; cross-OS regression verified in [G05 CI 46208515016][g05] ([G04 exact-SHA CI 46206593118][g04] failed before Linux Clippy fix) |
| `G05.identity-gpu-reporting` | G05 | PASS | `4b05e3b` | `windows_and_linux_x86_64` | `chromium` | `tests/identity/{consistency,persistence,isolation}.rs`; [CI 46208515016][g05]; Gitleaks `46208514936`; CodeQL `46208514855` |
| `G06.proxy-network-fail-closed` | G06 | PASS | `2bb9c34` | `windows_and_linux_x86_64` | `chromium_and_firefox` | `tests/network/{native_routing,proxy_auth}.rs`; [CI 46210080215][g06]; Gitleaks `46210079735`; CodeQL `46210079887` |
| `G07.firefox-backend-isolation` | G07 | PASS | `a6d68a9` | `windows_and_linux_x86_64` | `firefox` | `tests/native/firefox_smoke.rs` and `tests/native/end_to_end_runtime.rs` (backend isolation and worker launch; compiled binary acceptance is separate); [CI 46211418177][g07]; Gitleaks `46211417969`; CodeQL `46211417711` |
| `G08.mobile-device-simulation` | G08 | PASS | `3defdba` | `windows_and_linux_x86_64` | `chromium_and_firefox` | `tests/identity/mobile.rs`; `devices/catalog-v1.json`; [CI 46212663557][g08]; Gitleaks `46212663347`; CodeQL `46212663376` |
| `G08.iphone-testing-only-honesty` | G08 | PASS | `3defdba` | `windows_and_linux_x86_64` | `chromium_and_firefox` | `tests/identity/mobile.rs` (`iphone_emulation_requires_testing_only_and_reports_limits`); [device compatibility](../device-compatibility.md) |
| `G09.tuf-verified-updater` | G09 | PASS | `a2fd33c` | `windows_and_linux_x86_64` | `chromium_and_firefox` | `crates/core-updater/tests/{trust,lifecycle}.rs`; [CI 46214714332][g09]; Gitleaks `46214713828`; CodeQL `46214713925`; [Upstream Watch 46214716901][g09-watch] |
| `G10.gui-themes-and-packaging` | G10 | PASS | `c85edb1` | `windows_and_linux_x86_64` | `control_plane` | `tests/native/gui.rs` (4 passed, including Support & Donate Ink-Violet EN/FA RTL panel and clipboard copy); README 8-wallet parity test in `core-domain`; offline `numera-core donate` and `--json donate` tests in `core-cli`; `tests/native/installation.rs` (5 passed); `xtask contracts-check`; [exact-SHA CI 46928789683][g16-ci] (original G10 [CI 46217256789][g10]) |
| `G11.adversarial-security-boundaries` | G11 | PASS | `0ec36ed` | `windows_and_linux_x86_64` | `control_plane` | `tests/security/adversarial.rs` (6 passed); [exact-SHA CI 46219573968][g11]; Gitleaks `46219573420`; CodeQL `46219573260`; [Release Acceptance 46219576515][g11-rel] |
| `G11.native-chromium-binary-acceptance` | G11 | PASS | `6e744e9` | `windows_and_linux_x86_64` | `chromium` | [Linux Chromium 158.0.8127.88 Build 46928809889][g16-chr-full] (`runnersio-32vcpu-ubuntu-2404`, 290,712,291 bytes, `sha256:e6186204c8f41973ff70ed34b69a41f4409c8e2394f3a9fb375694d3c7d03957`) and [Windows Chromium 159.0.8154.34 Build 47112040558][g17-chr-win] (`avrea-windows-2025-16-vcpu`, 287,014,710 bytes) both compiled and packaged patched Chromium from source. [Browser E2E 46938630338][g16-e2e-both] passed 11/11 against both Linux compiled engines, including live `blink_cpp_patches`, Playwright CDP, Puppeteer CDP, Selenium ChromeDriver, HTTP proxy routing, and NCB-2 session lifecycle. Waves 1-3 patch series (`0001`-`0011`) verified `--fuzz=0` on 158 and 159; see [dual-engine parity](../dual-engine-parity.md). |
| `G11.native-firefox-binary-acceptance` | G11 | PASS | `d21d816` | `windows_and_linux_x86_64` | `firefox` | [Linux Firefox 161.0 Build 46772719717][g14-ff-full] (83,123,966 bytes, `sha256:7cc052f5582e76c2a98e2141c36f529798d715e7735f35b44a99b8ccff46e1ff`) and [Windows Firefox 161.0 Build 47046919254][g17-ff-win] (`avrea-windows-2025-16-vcpu`, 122,267,722 bytes) both compiled and packaged patched Firefox 161.0 from source. [Browser E2E 46938630338][g16-e2e-both] verified Puppeteer WebDriver BiDi, Selenium GeckoDriver, and live `gecko_cpp_patches`. Waves 1-3 patch series (`0001`-`0008`) verified `--fuzz=0` and `generate_static_pref_list.py` on 161.0; see [dual-engine parity](../dual-engine-parity.md). |
| `G11.windows-authenticode-and-tuf-signing` | G11 | PASS | `ab5ef5d` | `windows_and_linux_x86_64_and_arm64` | `control_plane` | [Release v0.3.0][g17-v030] ([Release Acceptance 46957477822][g17-rel]; prior baseline [v0.2.0][g14-v020] / [46695887077][g14-rel]) built all 4 native 64-bit targets (`windows-x64`, `windows-arm64`, `linux-x86_64`, `linux-aarch64`), Authenticode-signed all x64 and arm64 Windows EXEs and MSIs with DigiCert RFC 3161 timestamps (`D0D3BB48576544064D44E1175106027BCF29875A`), signed and verified live monotonic Ed25519 TUF v1.0.37 metadata version `2` against `docs/signing/tuf-root.json`, and verified detached CMS `.sig` files, `sha256sums.txt`, and `gh attestation verify`. Windows x64 ZIP: `sha256:e1fb7453c5e9e324b1f40ddd8cfbcd6820b406bf6938fb89a5b90f97e6f9b54a`. |
| `G11.upstream-engine-benchmarks` | G11 | PASS | `c85edb1` | `linux_x86_64` | `chromium_and_firefox` | [Browser E2E 46938630338][g16-e2e-both] passed matched benchmarks for both compiled engines (`outcome=PASS`): Numera Chromium 158.0.8127.88 (`startup_ms=649.97`, `dom_ready_ms=681.39`, `elapsed_ms=879.71`, `peak_rss_mib=308.01`) versus unmodified Google Chrome (`startup_ms=1848.60`, `dom_ready_ms=1870.16`, `elapsed_ms=2032.54`, `peak_rss_mib=215.62`); Numera Firefox 161.0 (`startup_ms=356.80`, `dom_ready_ms=467.79`, `elapsed_ms=733.30`, `peak_rss_mib=238.06`) versus unmodified system Firefox (`startup_ms=17915.18`, `dom_ready_ms=18422.50`, `elapsed_ms=20273.98`, `peak_rss_mib=238.84`). The [workload catalog](../../tests/performance/workloads.json) defines raw metrics only. |

## Release trust and signing separation

GitHub Actions build-provenance attestations (`actions/attest-build-provenance`) prove which workflow built an archive. Windows Authenticode signs x64 and arm64 executables and MSI installers. Detached CMS `.sig` files cover every release asset. Ed25519 TUF v1.0.37 publisher signatures (`tuf-root.json`, `tuf-targets.json`, `tuf-snapshot.json`, `tuf-timestamp.json`) authorize update metadata and exact package digests against `docs/signing/tuf-root.json`. Build provenance does not substitute for publisher signatures. All four layers passed on Release v0.3.0 (monotonic metadata version 2) in the protected `numera-signing` environment.

## Follow-up notes

All 16 acceptance matrix requirements are PASS on `main`, including both Linux and Windows source builds of patched Chromium and Firefox plus Release v0.3.0. All public CI, security, E2E, and protected `numera-signing` workflows stay on free GitHub-hosted runners; manual heavy source builds route via `workflow_dispatch`. See [dual-engine parity](../dual-engine-parity.md) for the exact scope, verification status, and excluded features of Waves 1-3.

[g01]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46200157526
[g02-preflight]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46202574204
[g02-ci]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46202571873
[g03]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46205045724
[g04]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46206593118
[g05]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46208515016
[g06]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46210080215
[g07]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46211418177
[g08]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46212663557
[g09]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46214714332
[g09-watch]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46214716901
[g10]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46217256789
[g11]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46219573968
[g11-rel]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46219576515
[g14-rel]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46695887077
[g14-v020]: https://github.com/KiaroSama/Numera-Core-Browser/releases/tag/v0.2.0
[g14-chr-linux]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46695986944
[g14-chr-win]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46695995624
[g14-ff]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46703731557
[g14-ff-full]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46772719717
[g16-ci]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46928789683
[g16-chr-full]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46928809889
[g16-e2e-both]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46938630338
[g17-rel]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46957477822
[g17-v030]: https://github.com/KiaroSama/Numera-Core-Browser/releases/tag/v0.3.0
[g17-ff-win]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/47046919254
[g17-chr-win]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/47112040558
