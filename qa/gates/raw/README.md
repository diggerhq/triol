# qa/gates/raw: G1, audit synthetic execution

Independent grading of B06 (`integration/raw`) by an evaluator who did not write it. Nothing
here edits B06. Result: [`grade.json`](grade.json). Terminal artifact: [`g1.cast`](g1.cast)
(`asciinema play qa/gates/raw/g1.cast`) and [`g1-serial.txt`](g1-serial.txt), one cold boot's
serial console.

```sh
python3 qa/gates/raw/grade.py                       # ~30 s; writes qa/gates/raw/build/grade.json
python3 qa/gates/raw/grade.py --out qa/gates/raw/grade.json --artifacts qa/gates/raw
```

Same tools as `integration/raw/check.sh` (rust 1.90.0 with `aarch64-unknown-none-softfloat`,
QEMU with `virt-8.2`, LLVM, python3). Exit 0 on pass, 1 on fail.

## What it checks

1. **Clean build**: deletes `integration/raw/build`, runs B06's `check.sh`, then builds the
   G1 ELF again in a second target dir and records whether the hash matches.
2. **Ten consecutive cold boots**: a new QEMU process each, through the real T0 runner with a
   fresh random challenge. Each record must pass, replay (`t0 replay`) and pass this
   script's own judge: the exact G1 record sequence, guest exit 37 twice, one fault
   (`GUARD`), `CLEAN 0 0`, no panic, no untyped output.
3. **Chosen challenges** through this script's own QEMU driver, not t0.py: zeros, ones,
   ascending, newlines, bytes spelling `T0 END`/`T0 PANIC`, random.
4. **Trap evidence from QEMU itself** (`-d int`): exactly one EL0 data abort (EC 0x24,
   translation) with FAR in the guard page below the stack top, exactly 10 EL0 SVCs and no
   EL1 fault. Cross-checked with the ESR and FAR printed by the `diag` build, whose frame,
   table and descriptor counts must return to the baseline after each task.
5. **kernel.md negatives on the real binary**:

| Negative | How | Must be rejected as |
|---|---|---|
| deliberate kernel panic | guard_fault Mach-O magic zeroed inside the real ELF | `panic`, serial shows `T0 PANIC image …` |
| timeout | guard_fault's faulting load replaced by `b .` | `timeout` |
| wrong exit code | success payload's `mov x0, #37` made `#36` | `wrong_status` (`T0 EXIT 1 36`) |
| missing terminal record | `T0 EXIT 3 37` dropped from a real boot's serial | `missing_terminal` |
| forged output | a second `T0 EXIT 1 37` injected into real serial | `duplicate_terminal` |
| forged output | boot 1's transcript replayed against a new challenge | `wrong_challenge` |
| stale challenge | the same replay, boot 1 declared stale | `stale_challenge` |
| unexpected panic | a `kernel panic` line injected into real serial | `panic` |
| privileged page | guard_fault loads from kernel text (0xffff800040200000) at EL0 | `T0 FAULT 2 PROTECTION`; QEMU shows the EL0 abort at that FAR; tasks 3, `CLEAN 0 0` and `END` follow |

6. **B06's negative vectors** (`integration/raw/vectors/b06-v0.json`), run again, each for
   its own reason; the G1-shaped ones also fail this script's own judge (its negative
   control).
7. **Corrupted transcripts**: boot 1's record with the exit status edited (with and without
   a fixed-up hash), the challenge edited, and events dropped; `t0 replay` must refuse each.

Builder 1 is a thread machine (committed `grade.json`); builder 2 is the GitHub Actions
row `G1 qa/gates/raw`, a clean checkout that runs the whole grader.

Scope: a synthetic execution result only. Original payloads at EL0 under QEMU TCG; no
compatibility, hardware or performance claim.

Original code written for Tirol by the G1 evaluator; standard library only.
