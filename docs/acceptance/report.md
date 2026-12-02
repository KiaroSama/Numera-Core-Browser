# Release acceptance report

Generated: 2026-12-02T01:45:00Z
Repository: `KiaroSama/Numera-Core-Browser`
Source matrix: [matrix.json](matrix.json)

The [acceptance matrix](matrix.json) records 14 PASS, 2 BLOCKED, 0 NOT_RUN, and 0 FAIL across 16 requirements for Numera Core Browser. These results verify the pure-Rust control plane, all 26 NCB-2 daemon operations, dual-engine Chromium and Firefox worker launch with private stdin bootstrap and loopback proxy relay, mobile device simulation, live daemon-wired pure-Rust GUI, 4-target 64-bit packaging, adversarial security boundaries, protected Windows Authenticode signing for x64 and arm64, live Ed25519 TUF v1.0.37 release signing on Release v0.2.0, full Linux source compilation of patched Firefox 161.0 with 10/10 live E2E and matched Firefox benchmarks, and Chromium 158.0.8127.88 stage-1 Blink WTF compilation (19,140 Ninja targets) with all 4 C++ patches applied. Full linked stage-2 Chromium `chrome` packaging and the matched Chromium benchmark remain open on standard 4-core hosted runners.

## Outcome summary

| Outcome | Count |
| --- | ---: |
| PASS | 14 |
| BLOCKED | 2 |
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
| `G11.native-chromium-binary-acceptance` | G11 | BLOCKED | `c0fde3b` | `windows_and_linux_x86_64` | `chromium` | All 4 Blink/GPU C++ patches verified and applied on extracted Chromium `158.0.8127.88` ([Linux 46695986944][g14-chr-linux]) and `159.0.8154.34` ([Windows 46695995624][g14-chr-win]); [Linux stage-build 46754856096][g14-chr-stage1] compiled all 19,140 Ninja targets for `third_party/blink/renderer/platform/wtf:wtf` with Chromium Clang/Rust/sysroot/Node/Dawn Go 1.26.6/GN/Ninja (`chromium-checkpoints-linux_x86_64`, `sha256:86b2594d438e5cfb87cfa386645bdaaddbb87def3da8f8d94a006e91a0b4181f`); [Browser E2E 46790050759][g14-e2e-compiled] passed Playwright CDP, Puppeteer CDP, Selenium ChromeDriver, HTTP proxy routing, and live NCB-2 daemon lifecycle on baseline Chrome 158. Full linked stage-2 `chrome` packaging (~58,000 targets) remains pending a larger builder. |
| `G11.native-firefox-binary-acceptance` | G11 | PASS | `85e8a65` | `linux_x86_64` | `firefox` | [Firefox Source Build 46772719717][g14-ff-full] compiled and packaged patched Firefox `161.0` (`firefox-161.0.en-US.linux-x86_64.tar.xz`, 83,123,966 bytes, `sha256:7cc052f5582e76c2a98e2141c36f529798d715e7735f35b44a99b8ccff46e1ff`); [Browser E2E 46790050759][g14-e2e-compiled] passed 10/10 against that package including Puppeteer WebDriver BiDi, Selenium GeckoDriver, and live `gecko_cpp_patches` verification (`screenWidth=1600`, `screenHeight=900`, `hardwareConcurrency=8`, `maxTouchPoints=2`, `webglVendor="Numera Verified Vendor"`, `webglRenderer="Numera Verified Renderer"`). Dual-OS `source_verify` passed in [46703731557][g14-ff]; Windows `full_build` remains dependent on MozillaBuild. |
| `G11.windows-authenticode-and-tuf-signing` | G11 | PASS | `30f1cf2` | `windows_and_linux_x86_64_and_arm64` | `control_plane` | [Release v0.2.0][g14-v020] ([Release Acceptance 46695887077][g14-rel]) built all 4 native 64-bit targets (`windows-x64`, `windows-arm64`, `linux-x86_64`, `linux-aarch64`), Authenticode-signed all x64 and arm64 Windows EXEs and MSIs with DigiCert RFC 3161 timestamps (`D0D3BB48576544064D44E1175106027BCF29875A`), signed and verified live Ed25519 TUF v1.0.37 metadata against `docs/signing/tuf-root.json` (8 targets + signature, link, and v2-to-v1 rollback negative controls), and verified detached CMS `.sig` files, `sha256sums.txt`, and `gh attestation verify`. Windows x64 ZIP: `sha256:bec3c87fe311a7e626d47ff2cfba5e18bc0e48023fbb69837a866819adecd0ff`. |
| `G11.upstream-engine-benchmarks` | G11 | BLOCKED | `85e8a65` | `windows_and_linux_x86_64` | `chromium_and_firefox` | [Browser E2E 46790050759][g14-e2e-compiled] passed the matched Firefox benchmark (`outcome=PASS`): compiled Numera Firefox 161.0 (`startup_ms=471.43`, `dom_ready_ms=590.08`, `elapsed_ms=947.03`, `peak_rss_mib=238.22`) versus unmodified system Firefox 160.0 (`startup_ms=17681.23`, `dom_ready_ms=18528.82`, `elapsed_ms=19768.21`, `peak_rss_mib=269.46`), and recorded Chromium runner-baseline timings (`startup_ms=360.73`, `dom_ready_ms=413.49`, `elapsed_ms=541.91`, `peak_rss_mib=222.79`). Matched Chromium comparison remains pending a full linked stage-2 Chromium `chrome` binary. The [workload catalog](../../tests/performance/workloads.json) defines raw metrics only. |

## Release trust and signing separation

GitHub Actions build-provenance attestations (`actions/attest-build-provenance`) prove which workflow built an archive. Windows Authenticode signs x64 and arm64 executables and MSI installers. Detached CMS `.sig` files cover every release asset. Ed25519 TUF v1.0.37 publisher signatures (`tuf-root.json`, `tuf-targets.json`, `tuf-snapshot.json`, `tuf-timestamp.json`) authorize update metadata and exact package digests against `docs/signing/tuf-root.json`. Build provenance does not substitute for publisher signatures. All four layers passed on Release v0.2.0 in the protected `numera-signing` environment.

## Steps required to clear open blockers

1. Execute stage-2 full linked Chromium `chrome` compilation through `.github/workflows/chromium-source.yml` (`stage-build`, `stage_index=2`) on a larger Linux runner and run `.github/workflows/browser-e2e.yml` with `chromium_artifact_run_id` to prove live `blink_cpp_patches` and matched Chromium benchmarks.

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
[g14-chr-stage1]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46754856096
[g14-ff]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46703731557
[g14-ff-full]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46772719717
[g14-e2e]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46702012123
[g14-e2e-compiled]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46790050759
