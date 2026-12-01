# Release acceptance report

Generated: 2026-12-01T17:35:00Z
Repository: `KiaroSama/Numera-Core-Browser`
Source matrix: [matrix.json](matrix.json)

The [acceptance matrix](matrix.json) records 13 PASS, 3 BLOCKED, 0 NOT_RUN, and 0 FAIL across 16 requirements for Numera Core Browser. These results verify the pure-Rust control plane, all 26 NCB-2 daemon operations, dual-engine Chromium and Firefox worker launch with private stdin bootstrap and loopback proxy relay, mobile device simulation, live daemon-wired pure-Rust GUI, 4-target 64-bit packaging, adversarial security boundaries, protected Windows Authenticode signing for both x64 and arm64, live Ed25519 TUF v1.0.37 release signing and verification on Release v0.2.0, dual-OS C++ patch application on extracted Chromium and Firefox source trees, and live Playwright/Puppeteer/Selenium E2E plus raw baseline engine measurements. Full multi-hour source-compiled Chromium and Firefox binaries and matched unmodified-versus-Numera engine benchmarks remain open.

## Outcome summary

| Outcome | Count |
| --- | ---: |
| PASS | 13 |
| BLOCKED | 3 |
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
| `G10.gui-themes-and-packaging` | G10 | PASS | `0765094` | `windows_and_linux_x86_64` | `control_plane` | `tests/native/gui.rs` (3 passed); `tests/native/installation.rs` (5 passed); `xtask contracts-check`; [exact-SHA CI 46217256789][g10] |
| `G11.adversarial-security-boundaries` | G11 | PASS | `0ec36ed` | `windows_and_linux_x86_64` | `control_plane` | `tests/security/adversarial.rs` (6 passed); [exact-SHA CI 46219573968][g11]; Gitleaks `46219573420`; CodeQL `46219573260`; [Release Acceptance 46219576515][g11-rel] |
| `G11.native-chromium-binary-acceptance` | G11 | BLOCKED | `30f1cf2` | `windows_and_linux_x86_64` | `chromium` | All 4 Blink/GPU C++ patches verified and applied on extracted Chromium `158.0.8127.88` ([Linux 46695986944][g14-chr-linux]) and `159.0.8154.34` ([Windows 46695995624][g14-chr-win]); [Browser E2E 46702012123][g14-e2e] passed Playwright CDP, Puppeteer CDP, Selenium ChromeDriver, HTTP proxy routing, and live NCB-2 daemon lifecycle on runner baseline Chrome 158. Full source-compiled Chromium binaries remain pending. |
| `G11.native-firefox-binary-acceptance` | G11 | BLOCKED | `70ecd0d` | `windows_and_linux_x86_64` | `firefox` | All 3 Gecko C++ patches verified and applied on extracted Firefox `161.0` on both Windows and Linux ([Firefox Source Build 46703731557][g14-ff]); [Browser E2E 46702012123][g14-e2e] passed Puppeteer WebDriver BiDi and Selenium GeckoDriver on runner baseline Firefox 160. Full source-compiled Firefox binaries remain pending. |
| `G11.windows-authenticode-and-tuf-signing` | G11 | PASS | `30f1cf2` | `windows_and_linux_x86_64_and_arm64` | `control_plane` | [Release v0.2.0][g14-v020] ([Release Acceptance 46695887077][g14-rel]) built all 4 native 64-bit targets (`windows-x64`, `windows-arm64`, `linux-x86_64`, `linux-aarch64`), Authenticode-signed all x64 and arm64 Windows EXEs and MSIs with DigiCert RFC 3161 timestamps (`D0D3BB48576544064D44E1175106027BCF29875A`), signed and verified live Ed25519 TUF v1.0.37 metadata against `docs/signing/tuf-root.json` (8 targets + signature, link, and v2-to-v1 rollback negative controls), and verified detached CMS `.sig` files, `sha256sums.txt`, and `gh attestation verify`. Windows x64 ZIP: `sha256:bec3c87fe311a7e626d47ff2cfba5e18bc0e48023fbb69837a866819adecd0ff`. |
| `G11.upstream-engine-benchmarks` | G11 | BLOCKED | `2d19745` | `windows_and_linux_x86_64` | `chromium_and_firefox` | [Browser E2E 46702012123][g14-e2e] collected single-variant raw runner-baseline measurements (Chromium: `startup_ms=419.46`, `dom_ready_ms=434.53`, `peak_rss_mib=223.57`; Firefox: `startup_ms=569.16`, `dom_ready_ms=727.33`, `peak_rss_mib=251.26`). Matched unmodified-versus-Numera comparison requires source-compiled Chromium and Firefox binaries for both variants. The [workload catalog](../../tests/performance/workloads.json) defines raw metrics only. |

## Release trust and signing separation

GitHub Actions build-provenance attestations (`actions/attest-build-provenance`) prove which workflow built an archive. Windows Authenticode signs x64 and arm64 executables and MSI installers. Detached CMS `.sig` files cover every release asset. Ed25519 TUF v1.0.37 publisher signatures (`tuf-root.json`, `tuf-targets.json`, `tuf-snapshot.json`, `tuf-timestamp.json`) authorize update metadata and exact package digests against `docs/signing/tuf-root.json`. Build provenance does not substitute for publisher signatures. All four layers passed on Release v0.2.0 in the protected `numera-signing` environment.

## Steps required to clear open blockers

1. Execute full source builds through `.github/workflows/chromium-source.yml` (`stage-build`) and `.github/workflows/firefox-source.yml` (`full_build`) to publish compiled Chromium and Firefox packages, then run `.github/workflows/browser-e2e.yml` against those source-built run IDs and complete matched unmodified-versus-Numera engine benchmarks.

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
[g14-e2e]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46702012123
