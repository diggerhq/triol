# I02-eval: run Darling's dylibs on Tirol and grade I02

You are I02's **independent evaluator**. You did not write I02 (its author is thread cs_pxe87q7vrckhtrfv) and you must not take fixes from it. Branch `worker/I02-eval`, draft PR "I02-eval: Darling dylibs on Tirol, graded", body says "Requested by Mohamed Habib".

## Why
I02 (#53, merged) measured the arm64 build: 398 Darling dylibs build, and every row says `loads_on_tirol: blocked` and `g3_cli: blocked`, because L04 and C05 were not there yet. Both are now accepted on main. The I02 accept still needs (see `planning/tasks.json` I02 `accept`):
1. A reproducible build log, with every table row reproducible from `research/darling-userland/build.sh`. A row that isn't reproducible is rejected (`verify.py`).
2. The table filled in: for each dylib, does it **load on Tirol** (linked against Tirol's L04 `libsystem_kernel`, not Darling's darlingserver bottom) and does it **pass the G3 CLI set**.
3. Evidence from a **guest run on Tirol (QEMU)**, graded against the reference profile (`qa/reference`, `qa/external`). Entry points that aren't implemented must trap as T0 UNSUPPORTED, never fake success.

## Work
- Rebuild with `research/darling-userland/run.sh` at the pinned `DARLING_REV`, and run `RESULTS=<out> ./check.sh`. Record any row that doesn't reproduce.
- Replace Darling's bottom with L04 and load the core stack (libsystem, libobjc, CoreFoundation, Foundation first) in a Tirol guest under QEMU, using C05 startup. Run the G3 CLI set there. Fill in `loads_on_tirol` and `g3_cli` per row **only from observed guest runs**. Leave rows you didn't run as `not-run`, never guessed.
- Write results under `research/darling-userland/eval/`: `results.json`, a short `REPORT.md` (the pass/fail verdict per accept clause, commands, guest log excerpts of a few lines), and a `check.sh` that re-verifies results.json against the logs. Keep the Git content to short observed facts: no Darling sources, binaries or large logs (A11). Put big logs or binaries in the Modal Volume `tirol-reference` at `I02-eval/<sha256>`, and never print the Modal token.
- Add a CI row for your check (offline part) in the PR body. Don't edit other paths.

## Working safely
Keep every command well under 10 minutes. Run the long build in the background with its log on disk. Commit and push after each step (build done, each batch of guest runs), so nothing is lost if the thread dies. No paid cloud VMs and no Limrun.

## Report
In the PR and in your reply:
- the verdict: PASS or FAIL for each accept clause;
- counts: built, loads, passes G3, traps UNSUPPORTED, not-run;
- the first blocker you hit.
A FAIL with honest counts is a valid result.

## Evaluation record

Claimed by `cs_62cp3v3qadh56hg9` on `worker/I02-eval` at base `1fbfc72b` (independent of #53).

[Draft #340](https://github.com/diggerhq/triol/pull/340) · [Report](../../research/darling-userland/eval/REPORT.md).
**FAIL** on load/G3 and guest evidence. With L04 substituted, the rebuilt libSystem's direct graph exceeded C05 at entry 33 before boot. 0 loads, 0 G3 passes, 0 T0 traps, 398 not-run. Negative control PASS. First build slice reproduced 65/398 rows, with the rest pending incremental compilation.
