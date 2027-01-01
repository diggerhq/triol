# D01 — third-party evaluation (frozen)

Owner path: `qa/external/`. Runs the **unmodified** jq 1.8.2 `jq-macos-arm64` release
binary (A03, SHA-256 `2d75340b…0eca07e`) on a reference Mac through the A09 harness and
freezes the observed results as the expected results for every later Tirol comparison.
A second, sealed holdout corpus (A03 `research/targets/holdout/sealed.json`) is evaluated
the same way; its identity and vectors never enter Git.

**Status:** primary corpus frozen (native). Holdout **blocked**: the opening has not
reached this evaluator (`holdout/result.json`).

## Reference Mac

Limrun macOS VM, approved by the project owner 2027-01-01, captured 2027-01-01:

| Field | Value |
|---|---|
| Product / build | macOS 27.2.1 / 26B131 |
| Kernel | Darwin 27.2.0, xnu-13432.41.4~25/RELEASE_ARM64_VMAPPLE |
| `hw.model` | VirtualMac2,1 (Apple M4 (Virtual)) |
| `sysctl.proc_translated` | 0 |
| `hw.pagesize` | 16384 |
| Python | 3.9.6 (`/usr/bin/python3`) |
| A09 `native_status` | native |

It is a virtual machine on Apple silicon, not bare metal; A09's rule accepts it as native
(untranslated Darwin arm64). Anything that depends on bare-metal behaviour is out of scope.

## Primary corpus

`cases/jq-1.8.2-macos-arm64.json`: 7 valid and 8 invalid original cases (arith, filter,
aggregate, @csv, --arg/-n, UTF-8 explode, slurp of a fixture file; parse error, compile
error, two runtime errors, missing file, `-e` on null, `halt_error(7)`, unknown option).
Each declares `expect` (valid = exit 0, invalid = nonzero) and the capture fails on a
class mismatch. Observed exits: 0 ×7; 5, 3, 5, 5, 2, 1, 7, 2.

`expected/jq-1.8.2-macos-arm64/` holds the A09 v0 records, one per case, plus the capture
summary. **Allowed differences: none** beyond A09's `pid-marker-v0` (jq prints no PIDs).

Repeatability: every case ran 3× per session, in 2 independent sessions; all 30 runs
per case agree, and the two result directories have the same digest
(`4b7e7ede542ee66a61b1f7462e799ba3425eb9bf5dacff3af5eaefbc79465db4`, 46 files).

## Commands

Linux (CI, no Mac):

```sh
qa/external/check.sh     # 21 tests: committed records, negatives, runner on fakes, holdout disclosure
```

On the reference Mac (copy `qa/` there; fetch jq with `research/targets/acquire.sh`):

```sh
python3 -m qa.external.runner host
python3 -m qa.external.runner capture --exe jq-macos-arm64 \
    --cases qa/external/cases/jq-1.8.2-macos-arm64.json --out out/primary-a --repeat 3
python3 -m qa.external.runner capture ... --out out/primary-b --repeat 3
python3 -m qa.external.runner compare out/primary-a/records out/primary-b/records \
    --cases qa/external/cases/jq-1.8.2-macos-arm64.json
```

A Tirol run is judged the same way: capture in the guest with the same case file, then
`compare qa/external/expected/jq-1.8.2-macos-arm64 OBSERVED --cases …`.

## Holdout

Only what the commitment scheme allows goes in Git (`holdout/result.json`): the sealed id,
status, and once captured the result-set SHA-256, counts and dependency classes. The case
file and records live under `/workspace/artifacts/D01/holdout/` on the evaluator's machine.

## Files

| Path | What |
|---|---|
| `runner.py` | Adapter over `qa.reference.harness` for a vendor binary: pinned-hash check, valid/invalid classes, predeclared differences, result-set digest |
| `cases/` | Public case vector |
| `expected/` | Frozen native records and summary |
| `holdout/result.json` | Holdout commitment status (no vectors) |
| `test_runner.py`, `check.sh` | Linux checks |
