# P03 run and grade an entire build

Runs P01's offline zlib 1.3.1 job (configure, build, test, plus re-running the built
`minigzip`) in the Tirol guest, under a cold and a warm cache. Each case is graded against the
recorded Mac reference (`pilot/workload/evidence/mac`), and the runtime features still missing
are ranked by how many steps they block.

**Status: harness and grading done; the guest run is blocked.** G3, P02 and F06 are not on the
base, so no step has run in the guest yet. Today the real guest path reports all 20 steps
blocked, with the first divergence being the missing P02 job API
(`evidence/guest/grade.md`). Acceptance is **not met**. It can only be met by a guest run.

## What is graded

20 steps: 2 cache conditions × (pass: configure, build, test, 2 probes; fail-test: 3 stages;
fail-compile: 2 stages). A case counts as `pass` only if every one of these holds:

- The report came from the Tirol guest: executor `tirol-guest`, guest host `darwin` with
  `tirol: true`, not a native reference, network denied, and the source and tree digests match
  the P01 pin and mutation.
- No step was skipped. A stage missing from the report, marked `skipped`, or left without an
  exit status is rejected (`fail`, "unacknowledged skip"). A skip the executor declares goes
  under `blocked` or `unsupported` and is never counted as a pass.
- P01's frozen expectation is met (verdict, failed stage, stages run, markers).
- The Mac outcome is matched: verdict, failed stage, stage names, exit codes and markers.
  When the guest used the same `cc`/`make` versions as the Mac (unchanged binaries), output
  hashes and artifact bytes must also be identical. With a different toolchain, byte
  differences are recorded in `notes`.
- The built artifacts are usable: for the good build, the semantic probes re-run `minigzip`
  on the target and must print the Mac's output exactly (the gzip OS byte `0x13` is Darwin;
  Linux gives `0x03`).
- Cold and warm agree. Cold starts each variant with an empty cache, and warm reuses that
  variant's cold cache and must report cache hits. The work tree is fresh in both runs. A pass
  whose other condition disagrees becomes `flaky`; a fail stays a fail.

The acceptance rule is: in both conditions, the good build and at least one intentional
failure grade `pass`. Results from a stub executor never count: a stub case that would have
passed is reported as `blocked`, with `would_grade: pass` on it.

Every run reports the same five counts for cases and for steps: pass, fail, unsupported,
blocked and flaky.

## Blocked-step ranking

`requirements.json` maps each step to the runtime capabilities it needs and the ticket that
owns each one. It is a **hypothesis** derived from `job.json`'s argv and the plan, not from a
guest trace. When the guest runs, the executor's observed `missing` list replaces it. The ranking
with only P01 accepted (`evidence/stub-blocked/grade.md`):

| Owner | Blocked steps | Capabilities |
|---|---|---|
| C06 | 20 | dynamic_exec |
| F06 | 20 | spawn_wait |
| I02 | 20 | shell_userland (20), make (10) |
| P02 | 20 | job_api |
| F01 | 16 | files |
| F09 | 16 | job_storage |
| F08 | 12 | toolchain |
| K02 | 12 | vm_interface |
| K05 | 12 | fs_semantics |
| K01 | 6 | threads |
| K03 | 6 | signals |
| G3 | 4 | public_cli |

## Stubs

These three needs were stubbed for this speculative start. When each one lands, re-run
`check.sh` and `benchmark.py run --executor guest`.

- **P02 `pilot/executor` (job API), not on base.** The assumed interface is
  `python3 pilot/executor/executor.py run --request REQ.json --out DIR`, writing
  `DIR/result.json`. REQ is what `benchmark.request()` builds: job, variant, condition,
  cache_dir, argv, env, artifacts, probes and `network: deny`. The result is P01's
  `result.json` plus `executor.kind: tirol-guest`, a guest `host` block and
  `cache: {condition, hits}`. It may instead carry `blocked: [{step, missing, detail}]` or
  `unsupported`. If P02 ships a different API, only `exec_guest` changes. Stand-ins are
  `stub-blocked` and `stub-replay`, which are test configuration only.
- **F06 `kernel/process` (spawn, exec, wait, pipes), not on base.** Stubbed as the
  `spawn_wait` capability in `requirements.json`. Every step needs it.
- **G3 `qa/gates/external` (graded transfer to a real CLI), not on base.** Stubbed as the
  `public_cli` capability. Only the artifact probes need it.

## Commands

```sh
pilot/benchmark/check.sh                           # 22 tests, the guest path, stub ranking, evidence freshness
python3 pilot/benchmark/benchmark.py plan          # the 20 steps and what each needs
python3 pilot/benchmark/benchmark.py run --executor guest --work W --out O
python3 pilot/benchmark/benchmark.py run --executor stub-blocked --accepted P01,P02 --work W --out O
python3 pilot/benchmark/benchmark.py grade --reports DIR --out O   # grade reports already on disk
```

Outputs: `O/reports/<condition>-<variant>.json` and `O/grade.json` / `O/grade.md`.
No network, Mac, Modal or cloud access is needed. The Mac side uses P01's recorded reference,
and there is no live Mac.

## Negative controls (test_benchmark.py)

Each of these is graded `fail`, `flaky` or `blocked`, never `pass`:

- a skipped step counted as success
- a stage flagged `skipped`
- a host (Linux) build shortcut
- a native Mac result passed off as a guest run
- a failure variant that did not fail
- Linux gzip bytes from the probe
- artifacts that were not re-run
- different bytes with the same toolchain
- a warm run with no cache hits
- network not denied
- an unknown executor
- cold/warm disagreement
- missing reports
- stub replay

One positive control checks that timing-only changes are ignored.
