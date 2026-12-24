# Device compatibility

[`devices/catalog-v1.json`](../devices/catalog-v1.json) defines `device-catalog-v1`. Its version tracks presets independently of Chromium releases, Firefox releases, and profile seeds. `Numera-Browser-core-cli doctor` reports the embedded catalog version and preset count without launching a browser. A listed preset is not evidence that an installed engine supports every feature.

| Mode | Chromium (Blink/V8) | Firefox (Gecko/SpiderMonkey) |
| --- | --- | --- |
| `desktop` | Covers Windows, Linux, and macOS persona presets (8 catalog presets total across 5 OS families). The runtime supplies screen geometry and input behavior; macOS persona on Windows/Linux is desktop-engine simulation, not native macOS Chromium/Safari. | Covers Windows, Linux, and macOS persona presets. `navigator.userAgentData` is intentionally absent. |
| `android-emulated` | CDP can emulate viewport, DPR, and touch. Android User-Agent Client Hints are supported on capable builds. Check screen and input readings against the requested preset. | `user.js` preferences and supported BiDi commands cover only part of the simulation. Do not assume Chromium parity or User-Agent Client Hints. |
| `ios-emulated` | `TestingOnly`. iPhone-like layout and interaction tests run on desktop Chromium. The preset leaves User-Agent Client Hints unset; that does not remove the API from Chromium. | `TestingOnly`. Layout and interaction tests run on desktop Firefox with the same partial coverage as other emulated modes. `navigator.userAgentData` remains absent. |

For each engine build, check viewport, screen size, `screen.availWidth`, `screen.availHeight`, DPR, `screen.orientation.type` and `.angle`, and CSS `@media (orientation)` separately. A viewport match does not establish that the screen or orientation APIs match. Check touch points and the CSS queries `pointer`, `any-pointer`, `hover`, and `any-hover` independently. Chromium CDP and Firefox preferences plus BiDi do not apply the same controls. Report any result that was not measured as unverified.

Compare only APIs available in each context: the document, same-origin iframe, dedicated worker, shared worker, and service worker. Worker checks do not substitute for WebGL or media checks, and a document result does not prove worker parity. Record the engine version and mark APIs that are absent separately from APIs that disagree.

`Strict` rejects a preset when the selected engine cannot meet its required behavior. `TestingOnly` permits limited simulation with those gaps reported. `ios-emulated` always requires `TestingOnly`. Do not treat an unverified result as a pass in either mode.

## Unsupported Capabilities and Limitations

- `ios-emulated` uses the selected desktop engine. It does not provide Apple Safari, WebKit, or the iOS runtime.
- Network traffic uses a desktop TLS and HTTP/2 stack, not the mobile OS networking stack or a cellular baseband.
- Simulation does not provide hardware device attestation, including Play Integrity, SafetyNet, DeviceCheck, or App Attest.
- Media and codecs depend on the desktop engine and host. The presets do not provide Widevine L1 or Apple FairPlay.
- Mobile simulation offers no undetectability, account-safety, or genuine-phone guarantee.
