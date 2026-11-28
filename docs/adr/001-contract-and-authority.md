# ADR 001: Contract and authority

Status: Accepted  
Decision date: 2026-11-28

## Decision

The Manager, standalone CLI, and GUI launcher use [NCB-2](../../contracts/ncb-2/PROTOCOL.md): namespace `numera.core`, wire major `2`, initial schema revision `1`, and contract distribution `numera-core-contracts-v2`. This replaces NCB-1 for Core and is distinct from the Manager's older SDK adapter.

One `core-daemon` per user owns the durable SQLite journal. It records operations, idempotency bindings, and authority epochs, and reconciles ownership after a restart. An independent `core-engine-host` for each active profile retains native ownership of the browser process tree. Closing a client connection or restarting the daemon does not relinquish ownership or stop the browser.

Use an ACL-restricted named pipe on Windows and a private Unix-domain socket on Linux. Authenticate the OS peer and the registered client principal, then check the requested operation's scope. The optional stdio bridge forwards the same contract and detaches on close. It never owns the browser.

## Admission and decoding

The Manager delegates its admission decision with a grant scoped to the profile, launch, identity revision, storage, allowed actions, and authority epoch. The Manager must not launch the admitted profile through another backend. Core is the only native writer and OS lock holder for the profile; do not acquire the same non-reentrant lock twice. Standalone clients use equivalent local admission after authorization. The daemon must persist intent and obtain native exclusion before any browser spawn. If ownership is unclear after a restart, retain the evidence and require explicit recovery.

The decoder accepts UTF-8 JSON objects with a 1 MiB frame cap including LF. It rejects duplicate decoded keys at every depth, positional arrays where the schema requires objects, invalid UTF-8, trailing bytes, invalid enums, and unknown fields outside explicit versioned extensions. The daemon checks the namespace and wire major and negotiates schema and features before any mutation. A rejected frame has no side effects.

## Appearance boundary

`ChromeTheme` controls launcher and browser chrome only. `WebsiteAppearance` independently governs the preference exposed to sites, including `prefers-color-scheme`. Changing chrome, including resolving its `system` mode, must not rewrite website appearance or change the website-facing identity. The [theme tokens](../../contracts/ncb-2/theme-tokens-v1.json) apply only to chrome.
