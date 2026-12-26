# Google Cloud Spot Runner Guide

`scripts/gcp-spot-runner.ps1` and `tools/xtask/src/gcp_runner.rs` implement Numera Core Browser's disposable Google Cloud Spot runner selector for heavy Chromium and Firefox builds.

## Policy Defaults

- Max hourly cost: `$3.00/hr`
- Max total build budget: `$25.00 USD`
- Hard VM lifetime TTL: `5 hours` (`18,000 s`)
- Preemption risk limits: `>= 27` complete days, 30-day mean `<= 5%`, 7-day mean `<= 5%`, 7-day peak `<= 15%`
- Live capacity limits: obtainability `>= 0.70`, estimated uptime `>= 3,600 s`
- Quota awareness: respects `CPUS_ALL_REGIONS` dynamically (uses `n2-standard-8` / `n2-highmem-8` on 12-vCPU accounts and `pd-balanced` `300 GiB` boot disks).

## Four-Layer Self-Destruct

1. **Compute Engine API hard TTL:** `--provisioning-model=SPOT`, `--instance-termination-action=DELETE`, `--max-run-duration=18000s`, `--no-restart-on-failure`, `--no-deletion-protection`, and `--boot-disk-auto-delete`.
2. **Guest dead-man's switch:** Schedules OS shutdown at `4h55m` and immediately shuts down once the ephemeral `--jitconfig` job finishes.
3. **Controller `finally` teardown:** Deregisters the GitHub runner by ID, deletes the VM, and verifies absence before writing the receipt JSON.
4. **Zero-resource check:** Run `pwsh -File scripts/gcp-spot-runner.ps1 -VerifyClean` to verify zero leftover VMs, disks, IPs, or GitHub self-hosted runners.

## Commands

```powershell
# Read-only global Spot scan (zero cost)
pwsh -NoProfile -File scripts/gcp-spot-runner.ps1 -Target linux_x86_64 -PlanOnly

# Verify zero surviving cloud or GitHub runner resources
pwsh -NoProfile -File scripts/gcp-spot-runner.ps1 -VerifyClean
```

Credentials and private setup notes are never committed to this repository.
