# Release acceptance report

Generated: 2026-11-29T08:30:00Z
Repository: `KiaroSama/Numera-Core-Browser`
Source matrix: [matrix.json](matrix.json)

The [acceptance matrix](matrix.json) records 12 PASS, 3 BLOCKED, 1 NOT_RUN, and 0 FAIL across 16 requirements for Numera Core Browser. These results verify the pure-Rust control plane, all 26 NCB-2 daemon operations, dual-engine Chromium and Firefox worker launch with private stdin bootstrap and loopback proxy relay, mobile device simulation, live daemon-wired pure-Rust GUI, packaging, and adversarial security boundaries. They do not qualify compiled Chromium or Firefox binaries or approve a signed release.

## Outcome summary

| Outcome | Count |
| --- | ---: |
| PASS | 12 |
| BLOCKED | 3 |
| NOT_RUN | 1 |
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
| `G11.native-chromium-binary-acceptance` | G11 | BLOCKED | `pending-release` | `windows_and_linux_x86_64` | `chromium` | Linux `acquire-and-verify` passed ([46239159656][cr-linux]); Windows GNU tar extraction fix is queued for rerun; full compiled Chromium binaries are pending `stage-build` execution. |
| `G11.native-firefox-binary-acceptance` | G11 | BLOCKED | `pending-release` | `windows_and_linux_x86_64` | `firefox` | Windows and Linux `source_verify` passed ([46239161876][ff-src], Firefox 161.0 SHA-256 and SHA-512 verified); full compiled Firefox binaries are pending `full_build` execution. |
| `G11.windows-authenticode-and-tuf-signing` | G11 | BLOCKED | `pending-release` | `windows_x86_64` | `control_plane` | GitHub reported zero deployment environments. The protected `numera-signing` environment and its signing credentials have not been provisioned. |
| `G11.upstream-engine-benchmarks` | G11 | NOT_RUN | `pending-release` | `windows_and_linux_x86_64` | `chromium_and_firefox` | A matched unmodified-engine versus Numera comparison requires source-built Chromium and Firefox binaries for both variants. The [workload catalog](../../tests/performance/workloads.json) defines raw metrics only. |

## Release trust and signing separation

GitHub Actions build-provenance attestations (`actions/attest-build-provenance`) prove which workflow built an archive. Windows Authenticode signs an executable or installer. TUF publisher signatures authorize update metadata and exact package digests. Build provenance does not substitute for either signature. Release manifests stay marked `signed: false` until the repository owner provisions the protected `numera-signing` environment with signing credentials.

## Steps required to clear open blockers

1. Execute full source builds through `.github/workflows/chromium-source.yml` (`stage-build`) and `.github/workflows/firefox-source.yml` (`full_build`) to publish compiled Chromium and Firefox packages, then run native binary acceptance and matched upstream engine benchmarks.
2. Create the protected `numera-signing` deployment environment on GitHub with `SIGNING_CERT_PFX_B64`, `SIGNING_CERT_PASSWORD`, and publisher TUF keys, then publish a signed release tag through `.github/workflows/release-acceptance.yml`.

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
[cr-linux]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46239159656
[ff-src]: https://github.com/KiaroSama/Numera-Core-Browser/actions/runs/46239161876
