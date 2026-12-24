# Numera Browser Manager and NCB-2 (v0.6.0 Handoff)

The companion Numera Browser adapter lives in `engine-rust/src/browser/providers/numera_core_v2.rs`, with contract and transport boundaries in `numera_core_v2/contract.rs` and `numera_core_v2/transport.rs`. Keep `NCB2_CONTRACT_MAJOR = 2` explicit and route Manager requests through `CoreV2Transport`. This document is a Core-side handoff; it does not attest that the companion repository has already adopted `v0.6.0`.

## Executables and MCP entry (v0.6.0)

- Desktop runtime console: `Numera core Browser.exe` (Windows) / `Numera core Browser` (Linux), built from Cargo binary `numera-core-gui`.
- Headless multi-call CLI (includes `__daemon` and `__engine-host` internal modes): `Numera-Browser-core-cli.exe` (Windows) / `Numera-Browser-core-cli` (Linux).
- Stdio MCP server: `Numera-Browser-core-cli mcp` (35 sorted tools including `device_list` and `device_inspect`; supports MCP `2026-07-28` `server/discover` and `2025-11-25` `initialize`).
- Windows MSI uninstaller: `uninstall.exe`.

## Contract and authentication (28 operations)

Pin [`bundle.json`](../contracts/ncb-2/conformance/bundle.json) from a trusted Core revision. Verify namespace (`numera.core`), wire major (`2`), schema revision (`1`), and `manager` compatibility before use, then check file digests against that revision. Authenticate over the local IPC endpoint with `CoreClient::connect_with_range`. If authentication or negotiation fails, stop before sending any launch request. Keep bearer tokens out of URLs, logs, and persisted session records.

`cache.inspect` and `cache.purge` (added in `v0.4.0`, preserved in `v0.6.0`):
- `cache.inspect` (`EmptyRequest`) -> `CacheInspectionReport` (`total_bytes`, `file_count`, `skipped_locked_count`, `categories`)
- `cache.purge` (`CachePurgeRequest { categories, dry_run }`) -> `CachePurgeReport` (non-dry-run requires `PrincipalRole::Admin`)

## Launch recovery and Manager restart

Generate and retain the request ID before calling `launch_with_request_id`. If the reply is lost, reconnect as the same principal and retry the identical launch payload with the same request ID to recover the accepted operation. If the operation ID is known, call `get_operation`. Never issue a new launch ID or request ID to retry an ambiguous outcome.

For manually managed sessions, reconnect and call `list_sessions` after Manager restarts, then `get_session` or `attach_session` where authorized. A dropped Manager connection does not stop a running manual session.

## Automation attachment

Call `attach_automation` for an authorized session and honor the returned protocol and access scope. Keep the attachment reference separate from the loopback endpoint URL and never embed credentials in URL userinfo, queries, or fragments. A CDP attachment is not a native Playwright protocol connection.
