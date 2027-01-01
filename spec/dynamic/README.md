# C02 — runtime dependency profile

Owner path: `spec/dynamic/`. This is a **plan**, not an implementation. It combines the A03 observations of
the untouched vendor binary `jq-1.8.2-macos-arm64` (sha256 `2d75340b…ca07e`) with the A12 link planner run on
those same bytes. The result is a minimal profile in which every required item has a provider ticket or is
marked unsupported, plus a ranked dependency graph and a minimal sample for each missing class.

## Result

- **The first divergence is TLS.** On the untouched target, A12 `tplan` stops at `thread_local_variables`
  (`MH_HAS_TLV_DESCRIPTORS`, one 24-byte `__thread_vars` descriptor, 4-byte `__thread_bss`, thunk bound to
  `__tlv_bootstrap`). `--survey` lists nothing else.
- **The second divergence is the missing provider.** A *diagnostic* copy with the TLV markers cleared is
  kept in a temp directory and never committed or counted. On it, the next failure is `missing_dylib
  /usr/lib/libSystem.B.dylib`. With a synthetic flat provider that exports the 135 imported names, A12 plans
  all 1232 rebases and 135 binds, which matches A03's count. Dropping one export (`_malloc`) fails the whole load.
  A12's loader model therefore lacks only TLS for this target.
- **All 135 imports are strong and bound at load.** There are no weak imports, weak dylibs or lazy binds, so
  the guest libSystem must export every name before `main`, whether or not it is called. Names without an
  implementation must stop the task with `T0 UNSUPPORTED` and must never return success (`imports.stubs`).
- **No cache.** On macOS the provider exists only in the shared cache as an umbrella that re-exports
  sub-libraries. A12 rejects `reexport_dylib`, so C04 must ship one flat image at `/usr/lib/libSystem.B.dylib`.
- **The core path does not cover the normal case.** Reading stdin and files (`F01`), anonymous memory and the
  clock (`F02`), threads (`F03`) and abort/raise (`F06`) are all feature-track tickets. No ticket provides
  entropy (`arc4random`, stack guard seed).

Counts (generated): classes 7 modeled / 4 planned / 2 unsupported / 4 not required; services 3 planned /
8 needs-feature / 1 unsupported; imports 89 planned / 43 needs-feature / 3 unsupported. See [GRAPH.md](GRAPH.md).

## Status vocabulary

| Status | Meaning |
|---|---|
| `unsupported` | A12 rejects the mechanism on the target bytes, or no registry ticket provides a needed service |
| `needs-feature` | The provider is a `feature`-track ticket that is not on the core path |
| `planned` | A core ticket is assigned and nothing is implemented yet |
| `modeled` | A12 plans it on target bytes (fixups on the TLV-cleared diagnostic copy). The provider does not exist yet |
| `not-required` | Observed absent or not enforced, with the reason recorded |

There is deliberately no `implemented` or `pass` status. `check.py` rejects one with `FALSE_SUCCESS`, and it
also rejects any call sample whose `now` is not `pending`.

## Files

| Path | What |
|---|---|
| `providers.json` | The only hand-written input: classes, kernel services and family/symbol to provider map, with `basis` (observed or inferred) |
| `evidence/real-jq.json` | A12 `tplan` runs on the untouched target, with the diagnostic next divergence |
| `profile/jq-1.8.2-macos-arm64.json` | Generated profile: every class, service and import, with providers, blockers, samples and the sha256 of each input |
| `profile/jq-1.8.2-macos-arm64.graph.json`, `GRAPH.md` | Generated ranked graph and edges |
| `vectors/samples.json` | Minimal samples. `macho` samples run through A12 now, each with a positive control. `call` samples are provider vectors, pending |
| `vectors/bad_profiles.json` | 15 negative vectors. Each mutation must fail with its error code |
| `tools/` | `build.py`, `check.py`, `samples.py`, `real.py`, `common.py` (stdlib Python) |
| `evidence/check-real.log`, `evidence/env.txt` | The recorded run |

## Commands

```sh
spec/dynamic/check.sh          # unit tests, build --check, profile check, negative vectors, A12 samples
spec/dynamic/check.sh --real   # also fetch the target outside Git (acquire.sh) and re-observe it
python3 -I spec/dynamic/tools/build.py --write   # regenerate after editing providers.json
```

Needs python3 3.10+, plus cargo (Rust 1.85+) to build A12 `tplan` under `$TMPDIR`. `--real` also needs
network and curl. Rank rule: status, then stage (load, startup, call), then the number of dependent imports,
then id.

## Limits and unknowns

- Service assignments marked `inferred` come from public libc semantics, not from a trace. Without a
  reference Mac (A09 is blocked) or a guest run (C06), it is unknown which imports the `normal-add` case
  actually calls. Every import is required at link time either way.
- `modeled` for fixups rests on the TLV-cleared diagnostic copy and a synthetic provider. It shows the
  planner has no further loader gap. It is not a load of the target.
- A12 checks neither the 16 KiB segment alignment nor the code signature. Signature enforcement is recorded
  as not required, a choice the coordinator may revisit.
- `__DefaultRuneLocale` is a data ABI: ctype macros read its table layout inline. C04 must match that layout.
