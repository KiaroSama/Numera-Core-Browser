# Google Cloud Spot Runner Policy

`tools/xtask/src/gcp_runner.rs` implements the pure-Rust policy model, risk filter, and budget ledger for disposable Google Cloud Spot builds used to compile Chromium and Firefox engine packages.

## Policy Defaults

- Max hourly cost: `$3.00/hr`
- Max total build budget: `$25.00 USD`
- Hard VM lifetime TTL: `5 hours` (`18,000 s`)
- Preemption risk limits: `>= 27` complete days, 30-day mean `<= 5%`, 7-day mean `<= 5%`, 7-day peak `<= 15%`
- Live capacity limits: obtainability `>= 0.70`, estimated uptime `>= 3,600 s`
- Quota awareness: respects `CPUS_ALL_REGIONS` dynamically (`n2-standard-8` / `n2-highmem-8` on 12-vCPU accounts and `pd-balanced` `300 GiB` boot disks).

## Four-Layer Self-Destruct Model

1. **Compute Engine API hard TTL:** Spot provisioning with `DELETE` termination action, `max-run-duration` of `18000s`, no restart on failure, no deletion protection, and auto-deleted boot disks.
2. **Guest dead-man's switch:** OS shutdown scheduled at `4h55m` and immediate shutdown once the ephemeral job completes.
3. **Controller teardown:** Deregisters the ephemeral GitHub runner by ID, deletes the VM, and verifies absence before recording a receipt.
4. **Zero-resource check:** Confirms zero leftover VMs, disks, IP addresses, or ephemeral GitHub runners remain after every build.

Local operator scripts, cloud project identifiers, and credentials are never committed to this repository.
