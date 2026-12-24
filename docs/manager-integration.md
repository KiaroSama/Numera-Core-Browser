# Numera Browser Manager integration

## Manager-side scope

The Core repository owns the NCB-2 contract and the handoff. Keep `G:\Program Files\Portable\Scripts\Numera Browser` untouched until its owner approves the provider update. The Manager-side changes belong in `engine-rust/src/browser/providers/numera_core_v2.rs` and its adjacent `numera_core_v2/{contract,transport}.rs`. Keep `NCB2_CONTRACT_MAJOR = 2` explicit and route requests through `CoreV2Transport`. See the [provider handoff](manager-ncb2-integration.md) for the existing boundary.

## Pin and negotiate the contract

Pin [`contracts/ncb-2/conformance/bundle.json`](../contracts/ncb-2/conformance/bundle.json) from a trusted Core revision. Check `namespace: "numera.core"`, `wire_major: 2`, `schema_revision: 1`, and the `manager` compatibility range. Verify `bundle_digest` and each file hash against that pin before adopting the bundle. These hashes detect drift; they do not authenticate the publisher. The [protocol reference](../contracts/ncb-2/PROTOCOL.md) describes the wire envelopes and limits.

Open the local endpoint with `CoreClient::connect_with_range(endpoint, credential, 2, 2)`. The client authenticates and negotiates schema revision `1`. Stop before launch on authentication or negotiation failure. Supply the bearer token through a `CredentialRef` from protected storage. Keep it out of URLs, command-line arguments, logs, and persisted session records.

## Choose an engine and device preset

- On `profile.register`, use `RequestEnvelope.extensions["numera.engine_family"]` with `"firefox"` or `"chromium"`. Omit the extension for the Chromium default. Use the registered family in `LaunchSnapshot.engine`. If the selected package is unavailable, surface the error and keep the profile bound to its engine.
- To select a preset, put `RequestEnvelope.extensions["numera.device_preset_id"]` on both `launch.plan` and `session.launch`. Use an ID from [`devices/catalog-v1.json`](../devices/catalog-v1.json), such as `"desktop-windows-1080p"`, and keep `device_mode` consistent with the preset. The current convenience methods do not take an extension map; use `CoreClient::call` with a complete envelope when extensions are needed. Pass the same preset and snapshot back with the returned `plan_digest`.
- `snapshot.identity.strict: true` requests strict resolution. `false` allows `testing_only` simulation where the preset requires it. An iPhone-like preset can be used for layout and input planning only in `testing_only` mode. It cannot provide Safari, WebKit, iOS networking, or physical hardware. Use the [device compatibility guide](device-compatibility.md) and the acceptance evidence for the installed build; a resolved plan does not prove that a native launch can apply it.

## Recover launches and reattach

Retain the `request_id` before sending `session.launch`. If a reply is lost, reconnect as the same principal and replay the original request with the same ID, snapshot, plan digest, and extensions. If no extensions are needed, `launch_with_request_id` supplies the stable request ID. If the operation ID is already known, use `get_operation`. An accepted operation has not necessarily completed. Do not create a replacement request or launch ID to resolve an ambiguous outcome.

After Manager restarts, call `list_sessions`, refresh a known session with `get_session`, and use `attach_session` where authorized. A dropped connection does not stop a session. If Core reports `recovery_required`, surface it and leave the existing ownership intact. For event subscriptions, resume from the last processed sequence. If the cursor has expired, resynchronize from current state before subscribing again.

## Attach automation only where supported

Call `attach_automation` for an authorized session and honor the returned protocol, access scope, and fidelity note. Accept only credential-free loopback endpoint URLs. Treat the separate attachment reference as sensitive; never append it or its resolved credential as URL userinfo, a query parameter, or a fragment. Use only the protected credential exchange supported by the installed Core runtime.

Chromium CDP is distinct from the native Playwright protocol. Firefox WebDriver BiDi is distinct from CDP and requires its own supported backend. Do not substitute one protocol for the other. The current daemon's controlled test broker verifies authenticated discovery only; it does not serve WebSockets or CDP commands, and it does not establish native CDP or BiDi availability. Report `unsupported_capability` when the daemon cannot provide a live attachment.

## Match Manager chrome without changing websites

Consume [`contracts/ncb-2/theme-tokens-v1.json`](../contracts/ncb-2/theme-tokens-v1.json) at `token_revision: "1.0.0"`. Use the Ink-Violet dark and light palettes matching `Numera Browser` with their focus rings, `#b7adff` and `#5b4be0` respectively. Chrome theme changes stay isolated from website appearance.

Enforce `policy.website_appearance_isolated: true`. Apply a chrome theme change through `ChromeTheme` and preserve `WebsiteAppearance` independently. In particular, a Manager theme switch must not change a website's `prefers-color-scheme` value.

## Check component and release status separately

Expose independent `auto_stable` toggles for Core, Chromium, and Firefox. Disabling a toggle leaves manual checks and updates available for that component. Preserve pinned profile digests. Use the Core updater's [TUF 1.0.37 role model](adr/updates.md): verify the trust chain, expiry, rollback protection, and target digest and length before applying an update. An upstream version or CI build does not by itself authorize promotion.

Read `docs/acceptance/matrix.json` for the exact build and platform before showing an acceptance claim. Treat missing, blocked, or unrun evidence as unverified. Read the artifact's `package-manifest.json` for packaging status. The packaging step writes `signed: false`; a protected `numera-signing` job must have credentials and verify the resulting signature before the release can claim signed artifacts. Job or environment presence is not proof of signing.
