# Numera Browser Manager and NCB-2

The companion Numera Browser adapter belongs in `engine-rust/src/browser/providers/numera_core_v2.rs`, with the contract and transport boundaries in `numera_core_v2/contract.rs` and `numera_core_v2/transport.rs`. Keep `NCB2_CONTRACT_MAJOR = 2` explicit and route Manager requests through `CoreV2Transport`. This is a Core-side integration handoff; it does not attest that the companion repository has adopted these changes.

## Contract and authentication

Pin [`bundle.json`](../contracts/ncb-2/conformance/bundle.json) from a trusted Core revision. Check the namespace, wire major, schema revision, and `manager` compatibility before use, and verify the file digests against that revision. A bundle is not a signature. Authenticate over the local IPC endpoint with `CoreClient::connect_with_range`, requesting wire major 2 and schema revision 1. If authentication or negotiation fails, stop before sending any launch request. Keep the bearer credential out of URLs, logs, and persisted session records.

## Launch recovery and Manager restart

Generate and retain the request ID before calling `launch_with_request_id`. If the reply is lost, reconnect as the same principal and retry the same launch payload with the same request ID to recover the accepted operation. If the operation ID is already known, use `get_operation` directly. Do not issue a new launch ID or request ID as a retry for an ambiguous outcome.

For manually managed sessions, reconnect and call `list_sessions` after Manager restarts. Use `get_session` to refresh a known session and `attach_session` to reattach where authorized. A dropped Manager connection does not stop a manual session; do not launch a replacement merely because the connection was lost.

## Automation attachment

Call `attach_automation` for an authorized session and honor the returned protocol and access scope. Treat the attachment reference as sensitive and keep it separate from the loopback endpoint URL. Never insert credentials into URL userinfo, query parameters, or fragments. A CDP attachment is not a native Playwright protocol connection.
