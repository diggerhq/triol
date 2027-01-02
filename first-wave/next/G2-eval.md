# G2-eval: audit same-binary parity (gate G2)

You are G2's **independent evaluator**. You did not write C01, C07 or any ticket in their chain, and you must not take fixes from their authors. If you wrote any of them, stop and tell the coordinator. Branch `worker/G2`, draft PR "G2: Audit same-binary parity", body says "Requested by Mohamed Habib". You own only `qa/gates/native/`.

## What G2 asks (planning/tasks.json, G2)
Verify identical guest and native input digests, a controlled environment, outputs, errors, actual EL0 execution and the earlier gates. Add undisclosed test inputs and replay from scratch. Accept: native Mac version and a second guest run are captured; same byte hash; exact observable outcomes; no fallback; no new normalization after seeing failures. Report the specific binary and matrix, never platform-wide parity.

## Inputs
- Chain accepted on main: C01 (`fixtures/native`), C07 (`integration/native`, d2ae3905), K08 and K08-1.
- Private probe in the Modal Volume `tirol-reference`: `c01/ee6089470ea3569c36e44cbd30689b81fe24118775adcaad2b5f2c332bcf6b6b`. Pull it to a temp directory and check its full sha256 before use. Use `$MODAL_TOKEN_ID`/`$MODAL_TOKEN_SECRET` and never print them. The probe's identity, bytes and vectors stay **out of Git, CI and artifacts**. Run everything that touches it locally, and delete the temp directory when done. Don't rebuild the probe: a new build won't match the pinned sha.
- Native side: grade the frozen native Mac capture that comes with the probe and `fixtures/native`, plus the guest run, first. If the G2 accept text still calls for a fresh native Mac run, open **one** Limrun macOS device yourself through the thread `device` tool (not the bare `lim` CLI), capture, and delete the device immediately after. Only one VM at a time, never leave it idle, and put only our own test program's output in Git.
## Work
1. Replay the C07 grade from scratch on a clean checkout of main, in both isolated and shared modes, as a second guest run. Record the input digests on both sides.
2. Write undisclosed inputs of your own (at least 5: edge, Unicode, long, failure and an empty case). Derive their expected native outcomes only from the frozen native capture rules or mark them `not-graded-native`. Run them in the guest. Commit only hashes and counts for them, never the inputs.
3. Check for cheating: no fallback path (a host shortcut or Linux execution of the test), no normalization added after failures (diff the grader's normalization against C01's at acceptance), and actual EL0 execution (trap or serial evidence).
4. Produce the rung artifact via E07 (a short screen recording or screenshot of the guest run, captured with the E07 tooling under `qa/`), and attach it to the PR as a file (not in Git if it's over a few hundred KB). It must not show the probe's identity or any secret.
5. Under `qa/gates/native/` write `REPORT.md` (a verdict per accept clause, the binary named by hash only, the matrix, commands), `results.json` and a `check.sh` that re-verifies `results.json` offline without the probe. Add a CI row for that offline check in the PR body.

## Working safely
Keep every command well under 10 minutes, run long jobs in the background, and commit and push after each step. No cloud VMs and no spend beyond the single Mac device above.

## Report
State PASS or FAIL per accept clause, the matrix and counts, and the first blocker. A FAIL with honest counts is a valid result. When done, mark the PR ready and tell the coordinator the PR number once.
