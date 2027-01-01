# cloud/azure/qemu (AZ01): the G1 image on an Azure Arm64 VM under QEMU

B06's G1 kernel (`integration/raw`, unchanged) built and run with `integration/raw/check.sh` on one Azure Cobalt 100 VM, recorded with E07's capture bound to a fresh A08 challenge. Result: [`results.json`](results.json), page: [`evidence/INDEX.md`](evidence/INDEX.md).

| | |
|---|---|
| VM | `Standard_D2pls_v6` (Cobalt 100, Neoverse-N2, 2 vCPU, 4 GiB), swedencentral, Ubuntu 24.04.5 |
| `/dev/kvm` | absent (no nested virtualization on this size) → **TCG**, as the A08 profile pins anyway |
| QEMU | 8.2.2 (Ubuntu), `virt-8.2`; rustc 1.90.0; LLVM 18 |
| B06 `check.sh` on the VM | `CHECK PASS: B06` in 15 s (all positive runs, diag evidence, every negative control rejected for its own reason) |
| G1 cast | [`evidence/azure-r2-f2107f14.bundle/demo.cast`](evidence/azure-r2-f2107f14.bundle/demo.cast), A08 `pass` (11 records), accepted `pass` |
| T0 transcript vs CI-equivalent run | identical after substituting `CHALLENGE` (`t0_matches_ci: true`) |
| Negative control | the CI-equivalent cast (`ci-r2-dbe88db8`) resubmitted for the Azure ticket: `reject stale_challenge` |
| VM lifetime / cost | 222 s create→delete, ≈ $0.004 at $0.0662/h list price |
| Cleanup | script deleted VM, NIC, IP, NSG, VNet, OS disk; `az resource list` finds nothing named or tagged with the run |

```sh
cloud/azure/qemu/run.sh ci      # CI-equivalent capture on a non-Azure host (needs the B06 toolchain)
cloud/azure/qemu/run.sh azure   # az must be logged in with the AZURE_DEV_* service principal
cloud/azure/qemu/run.sh grade   # accept, replay negative control, INDEX.md, results.json
```

`azure` issues the round's ticket, creates every resource with the name prefix `tirol-az01-<utc stamp>` and tags `tirol=AZ01 run=<name>`, opens SSH only to the caller's address, ships this tree plus E07's `qa/demos` to the VM, runs [`remote.sh`](remote.sh), copies the evidence back and deletes everything from an `EXIT` trap, then fails (exit 9) if any resource named or tagged with the run is left.

## Deviations and stubs

- **No fresh resource group.** The `AZURE_DEV_*` service principal cannot create resource groups (`AuthorizationFailed` on `resourcegroups/write`). Resources go in the existing `oc-demo-weu` group, located in swedencentral, and the gone-proof is "no resource named or tagged with the run" instead of `az group exists`.
- **E07 is not merged.** `qa/demos` comes from branch `worker/E07` at `d2ed70b3`, unchanged (`E07_SHA` in run.sh).
- **"CI run" is CI-equivalent.** The Components workflow does not produce a cast, so `run.sh ci` runs the same check.sh and an E07 capture on the x86_64 thread host (QEMU 11.1.2, TCG), under a ticket issued earlier than the Azure one.
- **Rung 2, not 19.** E07's rung 19 (AZ01) has `expect: null`; the capture uses rung 2 (G1, `g1-success`), which is the same guest and sequence.
- **Attempt 1** (`evidence/azure-r2-da9400c3`, ticket issued, bundle never accepted): the G1 run passed, but the cleanup passed an invalid `--force-deletion` value and hid the error; the leftover check stopped with `CLEANUP INCOMPLETE` and the six resources were deleted by hand about 6 minutes after creation. Fixed (ordered `az resource delete` of every named/tagged resource, errors shown), then attempt 2 ran clean.

Cost line for `.coord/ledger.md` (coordinator): AZ01, 2 VMs one after the other, D2pls_v6 swedencentral, 5.9 + 3.7 min, ≈ $0.01 total.
