# L01-1 fix: make the kernel_fp_not_switched mutant deterministic

Take over PR #329 (branch `worker/L01-1`, head 28a200c7, ticket L01-1, owns `runtime/tlv`). The previous worker thread has ended.

Coordinator verification FAILED on one point: the `kernel_fp_not_switched` negative-control mutant was caught in only 8 of 10 runs. A negative control that passes by chance is not a control.

Do:
1. Make the harness detect `kernel_fp_not_switched` every time. For example, force a context switch between the TLV write and read on every run (deterministic preemption point or `-icount` with a fixed shift), or have the two threads use different TPIDR/FP values so a missed switch always shows, rather than relying on timer timing.
2. Run the mutant 10 times under QEMU and the pass build 10 times. Paste both 10/10 tallies in the PR body.
3. Keep every other existing check and mutant green. Stay inside `runtime/tlv`.
4. Push to `worker/L01-1` and keep #329 ready for review. Reply to the coordinator thread cs_39jnw55nwwd2dts8 with the tallies.

Nothing that costs money or needs hardware. Requested by Mohamed Habib.

## Worker log

Claimed by `cs_50gyshrx3cpc0rxx` on 2027-01-01 for #329.

Reported 2027-01-01 at #329 commit 3d9e8463. The parent clears FPSR and the
reuse worker sets QC before signalling completion. After join, a shared FP file
leaks QC into the parent regardless of timer placement.

- QEMU 10.0.13 pass build matched the 44-line vector 10/10.
- `kernel_fp_not_switched` failed the FPSR.QC check 10/10, including two boots
  where the arithmetic check passed. All 10 reached the end of the transcript.
- `runtime/tlv/check.sh` passed all 12 planner tests and caught all 13 mutants.
