# ADR: Signed updates and component activation

The updater uses the TUF 1.0.37 role model. Root metadata names the trusted keys and thresholds. Timestamp metadata binds the current snapshot, snapshot metadata binds targets metadata, and targets metadata authorizes exact package bytes. The updater verifies Ed25519 signatures with `verify_strict`, counts each authorized key once per threshold, and rejects expired or rolled-back metadata. CI provenance records where a build came from; publisher authorization is a separate signature decision. A build or upstream observation cannot promote itself.

Core, Chromium, and Firefox have independent update policies. Each defaults to `auto_stable = true`. Turning it off never disables manual checks or updates, and a pinned profile never advances silently.

Defer Core activation when the controller cannot hand over without interrupting running engine-host workers. Keep package digests leased by active sessions out of garbage collection. Upgrade native profile data copy-first, with a verified snapshot. Refuse a binary rollback that cannot read the current profile schema unless a compatible snapshot can be restored and verified.

GitHub Actions observes upstream releases every six hours and on manual dispatch. Clients schedule checks every 24 hours. These are schedules, not service guarantees. Observations do not authorize installation or promotion.
