# Release acceptance report

Generated: 2026-12-01T09:10:00Z
Repository: `KiaroSama/Numera-Core-Browser`
Source matrix: [matrix.json](matrix.json)

The [acceptance matrix](matrix.json) records 12 PASS, 3 BLOCKED, 1 NOT_RUN, and 0 FAIL across 16 requirements for Numera Core Browser. These results verify the pure-Rust control plane, all 26 NCB-2 daemon operations, dual-engine Chromium and Firefox worker launch with private stdin bootstrap and loopback proxy relay, mobile device simulation, live daemon-wired pure-Rust GUI, packaging, and adversarial security boundaries. Release v0.1.0 has verified Windows signatures and build provenance. Native browser acceptance and live TUF updates remain open.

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
| `G11.native-chromium-binary-acceptance` | G11 | BLOCKED | `bd18d25` | `windows_and_linux_x86_64` | `chromium` | Chromium Source Build Linux acquire-and-verify passed (46245367285). Chromium Source Build Windows acquire-and-verify passed (46245364899). Full source-compiled Chromium browser binaries are still pending. |
| `G11.native-firefox-binary-acceptance` | G11 | BLOCKED | `bd18d25` | `windows_and_linux_x86_64` | `firefox` | Firefox Source Build source_verify passed on Windows and Linux (46245369873). Full source-compiled Firefox browser binaries are still pending. |
| `G11.windows-authenticode-and-tuf-signing` | G11 | BLOCKED | `47add37` | `windows_x86_64` | `control_plane` | Protected GitHub environment numera-signing Release Acceptance run 46614148702 (tag v0.1.0, deployment 8191346805) signed all 5 Windows EXEs and MSI with SHA-256 Authenticode + DigiCert RFC 3161 timestamp (thumbprint D0D3BB48576544064D44E1175106027BCF29875A); Verified final ZIP (sha256:5955113e7f88626808d50d72b5c203652d3e434cba190613115f5e235c1196e1) extracted EXEs, detached CMS .sig files, sha256sums.txt, docs/signing/publisher.json, and gh attestation verify. Windows Authenticode, detached CMS signatures, and GitHub build provenance attestations passed on Release v0.1.0 (run 46614148702), but live online TUF update-repository signing and client update verification remain pending. Signed MSI: `sha256:e79033b8589024c14771756334a8a290e8a6b584094ceecbf1cdf6540968ed12`. |
| `G11.upstream-engine-benchmarks` | G11 | NOT_RUN | `pending-release` | `windows_and_linux_x86_64` | `chromium_and_firefox` | A matched unmodified-engine versus Numera comparison requires source-built Chromium and Firefox binaries for both variants. The [workload catalog](../../tests/performance/workloads.json) defines raw metrics only. |

## Release trust and signing separation

GitHub Actions build-provenance attestations (`actions/attest-build-provenance`) prove which workflow built an archive. Windows Authenticode signs an executable or installer. TUF publisher signatures authorize update metadata and exact package digests. Build provenance does not substitute for either signature. Windows release signing passed in the protected `numera-signing` environment. It does not authorize online TUF updates.

## Steps required to clear open blockers

1. Execute full source builds through `.github/workflows/chromium-source.yml` (`stage-build`) and `.github/workflows/firefox-source.yml` (`full_build`) to publish compiled Chromium and Firefox packages, then run native binary acceptance and matched upstream engine benchmarks.
2. Sign and publish the online TUF update metadata, then verify that a client can complete an update against it.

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
