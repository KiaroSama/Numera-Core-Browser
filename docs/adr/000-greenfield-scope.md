# ADR 000: Greenfield scope

Status: Accepted  
Decision date: 2026-11-28

## Decision

Rebuild Numera Core Browser from zero. Write the first-party Core, clients, updater, and build orchestration in Rust. The workspace pins Rust `1.100.1` (edition `2024`); that pin does not describe the upstream browser engines or their build tools. Keep Numera Browser (Manager) a separate project.

The active hosts are Windows x86-64 and Linux x86-64. Remove macOS host builds, 32-bit targets, and WebKit from the active scope. A macOS desktop identity preset still describes an emulated identity, not a supported host. Android and iOS modes are desktop emulation, not native mobile products.

Build genuine Chromium and Firefox packages from pinned upstream source and reviewable patches on free standard public GitHub-hosted Actions runners. Stock binaries, rebranded distributions, CEF, and Firefox artifact builds do not meet this requirement. Measure runner feasibility before claiming either engine can ship on a host. Keep upstream browser chrome and security protections intact.

The eligible first-party work is source-available under [`LicenseRef-Noncommercial-Network-ShareAlike-1.0`](../../LICENSE). Upstream and adopted patches retain their own license and notice obligations.

## Historical lessons

Previous work can inform tests, but no old Core crate, launcher, build script, checkpoint, or protocol is a dependency of the rebuild. The earlier Windows relocation failure motivates a fresh sandbox-access test of the relocated runtime. The old NCB-1 connection-bound lifecycle motivates a durable authority that outlives the client connection. Neither is a requirement to repair or revive the previous implementation.
