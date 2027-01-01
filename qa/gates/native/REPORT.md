# G2 independent evaluation

Claimed by the G2 evaluator (cs_bzykrb35g5axtjq3), independent of the implementation chain.
Clean main checkout 138c158b97546df437fc69261965fa3b83f9cc59.
The retrieved 34,632 bytes match the frozen native SHA-256
`ee6089470ea3569c36e44cbd30689b81fe24118775adcaad2b5f2c332bcf6b6b`.

## Reference

The frozen reference records macOS 27.2.1 (26B131), arm64, translation disabled,
16 KiB pages. G2 asks for the native version and a second guest run. The two
native sessions supply the version, so no new Mac was provisioned.

`git diff --exit-code 89bb776b HEAD -- fixtures/native qa/reference` is clean.
The accepted pid-marker-v0 rule remains unchanged. The guest grader joins writes
per descriptor and compares decoded bytes directly, including errors. It checks
exit and signal separately. G1 records a pass in qa/gates/raw/grade.json.

## E07 rung 3

[Play the cast](e07/r3-b6e10b4b/demo.cast) with asciinema. The separate
guest-only challenge boot uses the shared C07 adapter and `enforce-main`
without diagnostic output. The only further changes in the temporary test
driver were to pass the reserved input page's 16 bytes as a UTF-8 argument
to the echo operation instead of hex encoding them. Before issuing a ticket,
sample random 32-byte seeds until A08 derives valid NUL-free UTF-8. This
ensures the challenge fits argv. No seed was selected on guest behavior.

E07 issued a fresh rung 3 ticket, ran QEMU directly with input address
0x41000000 and [this sequence](e07/expect.json), then verified and consumed
the ticket. Both layouts returned the challenge and LF, exited zero, rejected
the two invalid launches and cleaned up. The recording contains only boot
and serial protocol data. It is separate from the private native matrix.

## Verdict

**PASS for the hash above and the 20 frozen cases only.** No blocking
divergence. Five additional cases have no native capture.

| Clause | Grade | Evidence |
|---|---|---|
| Native version and repeat | PASS | Two Mac sessions × three runs per case. Two fresh QEMU boots × two address layouts per case in every row below. |
| Same bytes | PASS | Full SHA-256 checked before use, checked again at embedding, exact inclusion in every graded ELF. No rebuild. |
| Inputs and environment | PASS | argv bytes, empty envp and fd 0 checked at guest entry in observed runs. Isolated case directory on Mac, seeded virtual files in guest. Relative paths only. |
| Outputs and errors | PASS | 400/400 matching launches. Per pass, 40 zero exits, 36 nonzero exits and four signal 6 terminations. No unsupported calls or residual descriptors. No mutating file cases. |
| EL0 and no fallback | PASS | The main replay recorded 80 lower-EL instruction aborts inside main text (EC 0x20, IFSC 15, FAR = ELR), page checks before RX and 6,992 SVC sites within guest executable segments. |
| Frozen rules | PASS | No reference or harness diff since C01. No guest output substitutions. |
| Earlier gate and controls | PASS | G1 audit bc33a5c5 passed. Each graded boot rejected missing library and overlap without executing those tasks. Default builds refused signed launch before publication. |
| Undisclosed replay | PASS for guest execution | Five distinct cases (edge, Unicode, long, failure, empty), two boots and two layouts each on shared observed. 20/20 agreed with literal stream and exit rules derived from frozen examples. All five are `not-graded-native` and excluded from parity totals. |

## Replay

Linux x86_64, Python 3.12, Clang and LLD 21.1.8, LLVM tools including
llvm-nm, Rust 1.90.0 with aarch64-unknown-none-softfloat, QEMU 11.1.2
virt-8.2 TCG, one CPU, 512 MiB. Local only, starting from the clean base above.

```sh
python3 -B fixtures/native/native.py verify
python3 -B integration/native/test_grade.py
export RUSTUP_TOOLCHAIN=1.90.0
for flags in '' '--observe' '--shared' '--shared --observe'; do
    python3 -I -B integration/native/private.py $flags "$C01_PROBE" || exit 1
done
```

| Source exported by driver | Baseline | Observed |
|---|---:|---:|
| Isolated b4dae4d5 with 49a6036b verifier and 9368d5d0 lab patch | 80/80 | 80/80 |
| Shared 19006c5c with enforce-main | 80/80 | 80/80 |
| Additional main 138c158b with enforce-main | — | 80/80 |

Case counts are 3 empty, 3 normal, 2 long, 2 Unicode and 10 failure.
The C07 driver exports pinned revisions even on main. For the additional
row I used a private copy with SHARED set to the clean base and collected
guest digests after each grade. Observation adds a pre-branch SVC in the
interpreter. Baselines omit it. The adapter supplies files, arguments and
layouts. I inspected the build and launch path through the QEMU command,
guest trap handler and serial grader. The local input was read-only and
non-executable. No host invocation or host-generated response path was used.

In [results.json](results.json), hash each input (argv, env, stdin_hex,
fixtures) and outcome separately as Python json.dumps with sorted keys,
ASCII escaping and compact separators. Hash each ordered list of 20 hex
digests the same way. All four observations per case had to match before
taking one per case. Guest inputs use observed argv and stdin, checked empty
envp and verified fixture bytes. Outcomes use serial streams and termination,
with no timeout and empty effects for this read-only matrix. The guest
does not supply a general filesystem snapshot. Held-out pairs use the
same per-case encoding. Private inputs and temporary builds were removed.

Run `qa/gates/native/check.sh` offline. It checks the pinned summary,
counts, digest equality, prior verdict and E07 replay. Changed mismatch
count and changed cast were each rejected in scratch copies. This checks
evidence integrity only. It cannot rerun private launches. Original evaluator
work under project policy, no imported code or license changes.
