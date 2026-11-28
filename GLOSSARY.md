# Glossary

| Term | Meaning |
| --- | --- |
| Numera Core Browser | The browser runtime that runs Chromium and Firefox profiles. It can run under the Manager or stand alone. |
| Manager (Numera Browser) | The separate application that owns managed workflows and decides which managed profiles may launch. |
| NCB-2 | The shared local contract for asking Core to do work and observing the result. |
| Core Daemon | The per-user authority that keeps track of operations, sessions, and ownership across client connections. |
| Engine Host | The independent owner of a running browser for one active profile. |
| Admission Grant | Scoped permission to launch a particular profile under a specific authority. |
| Authority Epoch | A generation of ownership authority. A grant from an older generation cannot authorize work under the current one. |
| Package Lease | A hold on an exact engine package that keeps it available while a live or recoverable session depends on it. |
| `EffectiveConfig` | The fixed record of what actually applies to a session, where those settings came from, and what the engine could not apply. |
| `CapabilitySet` | The supported, partial, and unsupported features reported for a specific engine, host, device mode, and transport. |
| `IdentitySeed` | A stable per-profile value from which Core derives repeatable identity settings. |
| `ChromeTheme` | The appearance of the browser controls or launcher. It does not change what websites see. |
| `WebsiteAppearance` | The independent policy for the appearance preference exposed to websites. |
| Emulated Device Mode | A desktop browser mode that applies supported Android or iOS device characteristics. It does not provide a physical phone, a native mobile OS, or Safari. |
