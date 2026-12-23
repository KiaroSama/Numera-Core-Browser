# NCB-2 protocol

NCB-2 uses namespace `numera.core`, wire major `2`, and initial schema revision `1`. Its contract distribution is `numera-core-contracts-v2`. The Manager (Numera Browser), standalone CLI/MCP (`Numera-Browser-core-cli`, including `mcp` stdio), and desktop GUI (`Numera core Browser`) use the same 28-operation contract. NCB-1 and the Manager's older SDK protocol are separate contracts.

## Transport and framing

- Use an ACL-restricted Windows named pipe or a private Linux Unix-domain socket. Authenticate the OS peer and a registered client principal, then authorize each operation separately. Bootstrap or register clients through an inherited private channel or restricted credential store. A port number or session ID does not authenticate a client.
- An optional stdio bridge forwards the same protocol. Closing it detaches the client and does not end browser ownership. Raw engine automation endpoints stay private to Core; external SDKs attach through an authenticated broker.
- A stream frame is one UTF-8 JSON object terminated by LF. The maximum is 1 MiB (`1_048_576` bytes), including LF. The decoder also accepts a frame body already separated from its LF and counts a trailing LF toward the cap when present. Reject an embedded LF, invalid UTF-8, trailing JSON, or trailing bytes or whitespace other than the single terminating LF.
- Reject duplicate decoded object keys at every depth, including within arrays. Reject positional arrays where a typed object is required, but allow arrays in fields that declare them. Reject invalid enum values and unknown fields outside an explicit versioned `extensions` map.
- Allow no more than 32 in-flight control requests per authenticated connection. Bound event queues and apply backpressure. There is no cumulative request limit or idle-client timeout that stops a browser.
- Measure request acknowledgement and query deadlines locally on a monotonic clock. An accepted launch, download, or update runs under its own execution policy and returns an operation ID promptly. Large exports use scoped artifact handles with length, digest, and expiry.

## Identifiers and wire values

| Type | Encoding |
| --- | --- |
| `RequestId` | Canonical lowercase hyphenated UUID v4 or v7 (36 ASCII characters). |
| `OperationId`, `SessionId`, `ProfileId`, `LaunchId` | Canonical lowercase hyphenated UUID (36 ASCII characters). |
| `PackageDigest`, `ConfigDigest` | `sha256:` plus exactly 64 lowercase hexadecimal characters. |
| `IdentitySeed` | Exactly 64 lowercase hexadecimal characters encoding 32 opaque bytes. |
| `SecretRef` | Opaque principal-scoped handle of 1 to 256 printable ASCII characters. No whitespace, raw credentials, or URLs containing `://`. |
| `ResourceGrantRef` | Opaque principal-scoped storage grant of 1 to 256 printable ASCII characters. No traversal via `..`. |

A reference is resolved under the authenticated principal. Possession of its text alone grants no access. Ordinary envelopes never carry raw secrets.

| Type | Values |
| --- | --- |
| `EngineFamily` | `chromium`, `firefox` |
| `HostPlatform` | `windows_x86_64`, `linux_x86_64` |
| `DeviceMode` | `desktop`, `android-emulated`, `ios-emulated` |
| `DesktopOsProfile` | `windows`, `macos`, `linux`; describes an identity preset, not a host target |
| `BuildPolicy` | `approved_stable`, `pinned_digest` |
| `LifetimePolicy` | `retain_until_explicit_stop`, `stop_on_explicit_owner_release` |
| `CapabilityStatus` | `supported`, `partial`, `unsupported` |
| `RetryHint` | `never`, `after_backoff`, `reconcile_first` |
| `ChromeThemeMode` | `light`, `dark`, `system` |
| `ProxyScheme` | `http`, `https`, `socks5`, `socks5h`; no aliases |

## Envelopes and negotiation

Each envelope carries `namespace` and `wire_major`. Only a request carries `schema_revision`. `?` marks an optional field unless the table specifies an explicit `null`.

| Envelope | Fields |
| --- | --- |
| `RequestEnvelope` | `namespace`, `wire_major` (`u32`), `schema_revision` (`u32`, at least `1`), `request_id` (`RequestId`), `deadline_ms` (`u32`, `1..=300000`), `operation` (`OperationName`), `payload` (typed for `operation`), `extensions?` (string-keyed map of JSON values) |
| `SuccessEnvelope` | `kind: "response"`, `namespace`, `wire_major`, `request_id` (`RequestId`), `status: "ok"`, `result` (typed for `operation`) |
| `ErrorEnvelope` | `kind: "response"`, `namespace`, `wire_major`, `request_id` (`RequestId`, or `null` when the input cannot be parsed), `status: "error"`, `error` (`CoreError`) |
| `EventEnvelope` | `kind: "event"`, `namespace`, `wire_major`, `stream_id` (string), `sequence` (`u64`), `operation_id?` (`OperationId`), `session_id?` (`SessionId`), `event` (typed event) |
| `CoreError` | `code` (`ErrorCode`), `message` (sanitized string, 1 to 1024 characters), `retry_hint` (`RetryHint`), `operation_id?` (`OperationId`), `safe_details` (sanitized string-to-string map, at most 32 entries) |

Preserve the request ID on semantic rejection when it can be safely recovered. `payload` must match the operation name; a matching field set alone does not override that check. Only declared extension maps allow forward-compatible fields. Check namespace and wire major and negotiate schema and features before any mutation. Rejected input has no side effects.

`HelloRequest` carries `min_wire_major` and `max_wire_major` (`min <= max`); `min_schema_revision` and `max_schema_revision` (`1 <= min <= max`); `client_name` (1 to 128 characters); `client_version` (1 to 64 characters); and `requested_features` (array of strings). `HelloResult` carries `selected_wire_major` (`2`), `selected_schema_revision`, `server_version`, and `negotiated_features`. The selected versions must fall within both peers' supported ranges. No overlap is a `protocol_mismatch`.

## Operations and authorization

Every row assumes an authenticated local connection. A grant for one operation or resource does not authorize another.

| Operation | Payload and result | Scope |
| --- | --- | --- |
| `hello` | `HelloRequest` returns `HelloResult`. | Authenticated client |
| `capabilities.get` | `CapabilityQuery` for engine, build, device, and transport returns `CapabilitySet`. | Read |
| `engines.list` | `EngineQuery` returns package inventory. | Read/package |
| `engines.verify` | `PackageDigest` returns a verification report. | Read/package |
| `engines.install` | Installs through the update verifier. | Package administrator |
| `engines.remove` | Removes through the update verifier; refuses active or recoverable leases. | Package administrator |
| `profile.register` | `ProfileRegistration` returns `ProfileView`. | Authorized technical profile/storage |
| `profile.inspect` | `ProfileRef` returns `ProfileView`. | Authorized technical profile/storage |
| `launch.plan` | `LaunchSnapshot` returns `LaunchPlan`, without writes, process spawn, or network probes. | Authorized profile |
| `session.launch` | `LaunchSnapshot` and `plan_digest` return `OperationAccepted`. | Valid profile admission grant |
| `session.get` | `SessionRef` returns `SessionView`. | Authorized session |
| `session.list` | `SessionFilter` returns authorized `SessionView` records. | Authorized sessions only |
| `session.attach` | `SessionRef` and attachment mode return `ObservationAttachment`. | Granted observation/control |
| `session.detach` | `SessionRef` and attachment mode return `ObservationAttachment` for the detach. | Granted observation/control |
| `session.stop` | `SessionRef` and `StopPolicy` return `OperationAccepted`. | Session stop |
| `operation.get` | `OperationRef` returns `OperationView`. | Operation owner/control |
| `operation.cancel` | `OperationRef` returns cancellation acknowledgement. | Operation owner/control |
| `events.subscribe` | `StreamRef` and `after_sequence` open a resumable event stream. | Matching observation |
| `automation.attach` | `SessionRef`, protocol, client version, and requested access scope return `AutomationAttachment`. | Session automation |
| `profile.snapshot` | `ProfileRef` and consistency policy return `OperationAccepted`. | Profile storage |
| `updates.check` | `UpdateSelection` returns `UpdateReport`. | Package administrator |
| `updates.apply` | `UpdateSelection` returns `OperationAccepted`. | Package administrator |
| `updates.rollback` | `RollbackSelection` returns `OperationAccepted`. | Package administrator |
| `updates.policy.set` | `UpdatePolicy` returns the stored policy revision. | Package administrator |
| `theme.set` | Session or launcher target and `ChromeTheme` return the effective theme report. | Matching UI/session |
| `diagnostics.collect` | `SanitizedDiagnosticRequest` returns a scoped artifact handle. | Explicit diagnostic |
| `cache.inspect` | `EmptyRequest` returns `CacheInspectionReport` with exact reclaimable bytes, file counts, and locked skips across allowlisted cache categories. | Authenticated client |
| `cache.purge` | `CachePurgeRequest` (`categories`, `dry_run`) returns `CachePurgeReport` after lease-safe cleanup (active profiles and leased packages stay untouched). | Admin for non-dry-run |

`ProfileRegistration` binds `profile_id`, engine family, `IdentityRequest`, and `ResourceGrantRef`. `ProfileView` reports the technical binding, identity revision, and compatible package and data formats. Core does not duplicate Manager groups, workflow records, or the Manager credential vault. Both managed and standalone profiles use the same technical registration operation after authorization.

## Launch and capabilities

A `LaunchSnapshot` is immutable. It contains `profile_id`, `launch_id`, `idempotency_key`, a Manager or local authority reference, the engine and build policy, device mode, required capabilities, identity request, startup URLs, authorized extension references, chrome theme and independent website appearance, storage grant, network policy, lifetime policy, and any operation execution budget with its cancellation behavior. The storage grant identifies registered roots and the profile binding; it does not give the client unrestricted filesystem authority.

`IdentityRequest` carries a schema revision, the persisted seed, requested device and environment values, and strictness. Its optional `desktop_os_profile` selects a `DesktopOsProfile` (`windows`, `macos`, or `linux`). If omitted, no desktop OS preset is requested. This field does not select the host platform. The request also covers language, timezone, screen, viewport and DPR, touch, pointer and hover, orientation, browser and device metadata, and supported graphics and media settings. `EffectiveConfig` freezes what the engine will apply for the session, each value's origin, unsupported requests, the seed derivation revision, native profile-data format, and exact package digest.

`LaunchPlan` reports the selected package, `EffectiveConfig`, supported and unsupported settings, warnings, migration and preparation requirements, and a digest. Planning does not create a session. Launch must revalidate authority, package, and configuration freshness and must not silently run a different plan.

`NetworkPolicy` allows direct access or a required proxy. A required proxy or proxy TLS validation failure terminates the attempt without falling back to direct access. Where needed, credentials resolve through a scoped `SecretRef` or a protected standalone credential store.

`CapabilitySet` contains `engine_family`, optional `package_digest`, `host_platform`, `device_mode`, `transport`, and `features`. Each feature contains `name`, `status`, `limitations` (array of strings), `implementation_revision`, and `evidence_refs` (array of strings). A UI setting cannot establish support. An emulated device mode does not establish physical hardware, a native mobile OS, or Safari support.

`ChromeTheme` changes browser chrome or launcher appearance only. `WebsiteAppearance` independently controls what sites see through `prefers-color-scheme`. Changing or resolving the chrome theme has no effect on website appearance or website-facing identity. The [chrome theme tokens](theme-tokens-v1.json) apply only to chrome.

## Operations, sessions, and event cursors

| Type | Fields |
| --- | --- |
| `OperationAccepted` | `operation_id`, `state: "accepted"`, `reconciliation_key`, `observed_at_utc` |
| `OperationView` | `operation_id`, `state`, `progress?`, `terminal_result?`, `terminal_error?`, `last_event_sequence` |
| `SessionView` | `session_id`, `profile_id`, `lifecycle`, `engine_family`, `package_digest`, `effective_config_digest`, `authority_epoch`, `attachment_capabilities`, `last_event_sequence` |

An operation starts `accepted` and normally advances to `running`. An `accepted` or `running` operation may move to `cancel_requested` before its terminal outcome is known. Terminal states are `succeeded`, `failed`, `cancelled`, and `outcome_unknown`; they are immutable. Cancellation acknowledgement records intent. Only a terminal observation confirms cancellation, and cancellation does not undo completed website actions.

A session normally advances from `admitted` to `starting`, `running`, `stopping`, and `stopped`. Failures move it to `failed` or `recovery_required`. The daemon does not silently reclaim ownership when recovery is required.

Core persists intent and idempotency bindings before spawn. `reconciliation_key` identifies that binding; it is not a credential. If the launch reply is lost, reconcile the original operation before attempting another launch. A request deadline is not evidence that execution failed or was cancelled.

Sequences survive reconnect. Resume with the same stream reference and `after_sequence` set to the last event the client processed. If the cursor has expired, Core returns `event_cursor_expired` with the earliest available sequence. The client must resynchronize from current state rather than silently skip missing events.

## Admission and ownership

The Manager delegates its admission decision with an `AdmissionGrant` that binds profile, launch, identity revision, storage scope, allowed actions, and authority epoch. It must not launch that profile concurrently through another backend. Standalone mode uses equivalent local admission issued by the daemon after authorization.

Both paths converge on the same Core admission. Core persists intent and obtains exclusive native access before spawn. It checks the native path identity as well as the logical profile ID so aliases do not create a second writer. Core is the only native writer and OS lock holder; the same non-reentrant lock must not be acquired twice.

One `core-daemon` per user owns the durable SQLite journal. The journal preserves the authority epoch, cryptographic owner nonce, native process identity, and lease on the exact engine package. The per-profile `core-engine-host` retains ownership of its native process tree independent of client and daemon connections. Windows uses an owned job containment boundary. Linux uses kernel ownership primitives and, where available, a delegated session cgroup. A process group alone is insufficient; a weaker fallback stays `partial` until crash and descendant tests prove the required behavior.

On restart, the daemon reconciles live engine hosts over authenticated worker channels. Do not reclaim a profile solely because a PID disappeared or a client disconnected. Ambiguous ownership requires explicit recovery; keep the evidence and keep recoverable package leases. Release native admission after verified cleanup, not after a stop acknowledgement.

Neither observation detach nor bridge closure is owner release. `retain_until_explicit_stop` keeps the session until explicitly stopped. `stop_on_explicit_owner_release` takes effect only on a deliberate owner release.

## Stable error codes

| Code | Meaning |
| --- | --- |
| `protocol_mismatch` | Namespace, wire major, or negotiated schema is incompatible. |
| `authentication_failed` | Core could not authenticate the caller. |
| `authorization_denied` | The authenticated caller lacks the required scope. |
| `invalid_configuration` | The request or selected configuration fails validation. |
| `unsupported_capability` | The requested feature is unavailable for the selected scope. |
| `missing_package` | The required engine package is absent. |
| `incompatible_engine` | The selected engine or build cannot satisfy the binding. |
| `incompatible_profile_data` | The selected reader cannot use the profile-data format. |
| `ownership_conflict` | Another authority holds exclusive ownership of the profile or native data. |
| `admission_timeout` | Admission did not complete within its deadline. |
| `insufficient_resources` | Required host resources are unavailable. |
| `proxy_failed` | The required proxy could not be used. |
| `tls_validation_failed` | TLS certificate validation failed. |
| `launch_failed` | Launch failed with a known outcome. |
| `signature_failed` | Signature verification failed. |
| `metadata_expired` | Required metadata is past its validity window. |
| `update_blocked` | Update policy or compatibility prevents the requested change. |
| `cancelled` | The operation reached the cancelled terminal state. |
| `outcome_unknown` | The result is uncertain and must be reconciled before retry. |
| `event_cursor_expired` | The requested cursor is outside retention and requires resynchronization. |
| `recovery_required` | Ownership or state requires explicit recovery. |
