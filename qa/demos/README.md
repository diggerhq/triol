# qa/demos (E07): milestone demo capture

Every rung of the v2 milestone ladder gets a serial-console recording (asciicast v2) or QEMU screenshots from the graded guest run. Each capture is bound to a one-shot A08 challenge, so a capture from an earlier run is rejected, and all submissions are listed with the evaluator's grade on one page: [`evidence/INDEX.md`](evidence/INDEX.md).

```sh
qa/demos/check.sh          # host only, ~2 s: unit tests on the A08 mock guest, committed evidence re-verifies
qa/demos/check.sh --qemu   # also builds the B03 harness and runs real QEMU captures (needs rustup 1.90.0, QEMU with virt-8.2)
```

## Flow

The evaluator runs every step; the implementer of a rung never does.

```sh
d="python3 -m qa.demos.demo --ledger qa/demos/evidence/ledger.jsonl"
T=$($d issue --rung 2 --by "<evaluator>")                       # one-shot ticket: a 32-byte seed
$d capture --ticket $T --out qa/demos/evidence/$T --qemu <kernel.elf>          # recording rung
$d capture --ticket $T --out qa/demos/evidence/$T --qemu <kernel.elf> --at "T0 END"   # screenshot rung
$d accept qa/demos/evidence/$T --ticket $T --grade pass --evaluator "<evaluator>" --note "..."
$d index                                                        # writes evidence/INDEX.md and index.json
```

`capture` also takes `-- COMMAND {challenge}` (any process, as A08 `t0 run`), `--expect-file` for a rung whose T0 transcript is not in `rungs.json` yet, and `--stand-in TEXT` to say that the run is not the rung's real guest.

## How a capture is bound

1. `issue` appends `{ticket, rung, seed, challenge}` to the append-only ledger. The challenge is A08's `sha256("tirol-t0-challenge-v0\0" ‖ seed)[:16]`.
2. `capture` runs the guest through A08's `t0.run` with that seed and the rung's expected T0 sequence, which must echo `CHALLENGE`. Every other ticket's challenge is passed to A08 as stale. The A08 record (`run.json`) holds every serial and stderr chunk, the seed and the verdict.
3. `demo.cast` and `transcript.txt` are pure functions of the record's serial events. Screenshot rungs run QEMU behind `tap.py`: when a serial line starts with a checkpoint prefix, the tap pauses the VM, takes a QMP `screendump`, resumes it, and only then forwards the line. It writes `E07 SCREEN <n> <serial offset> <w>x<h> <pixel sha256>` to stderr, so the screenshot's hash sits inside the A08 record. The guest cannot write to stderr.
4. `accept --ticket T` names the ticket the evaluator issued for this round. It appends `accept` with the grade, or `reject` with a reason. A ticket is consumed by its first accept.
5. `index` re-verifies every submission in ledger order and writes the page. A bundle changed after acceptance is listed as rejected.

## Rejection reasons

| reason | meaning |
|---|---|
| `stale_challenge` | the capture ran under a ticket that is already accepted, or under an earlier ticket than this round's (**the replay negative control**) |
| `wrong_ticket` | the capture ran under a later ticket than the one named for this round |
| `wrong_challenge` | the A08 record's seed or challenge is not the ticket's (for example, a capture moved to a fresh ticket) |
| `unknown_ticket`, `wrong_rung` | ticket not in the ledger, or issued for another rung |
| `tampered_record`, `record_not_reproduced` | `run.json` differs from its hash in `bundle.json`, or A08 `replay` does not reproduce its verdict, serial hash or seed→challenge |
| `tampered_cast` | `demo.cast` or `transcript.txt` is not the record's serial console |
| `tampered_screen`, `missing_screen` | PNG pixels differ from the dump taken in the run, the screens differ from the record's notes, or a screenshot rung has none |
| `screen_before_challenge` | on a passing run, a screenshot taken before the guest echoed the challenge |
| `unbound_sequence`, `bad_bundle` | expected sequence without `CHALLENGE`, or a malformed bundle |

The grade (`pass`, `fail`, `pending`) is the evaluator's. The A08 verdict column is the runner's machine result. "Challenge echoed" says whether the guest printed the challenge (guest-level binding) or only the harness bound it (ticket seed → record).

## Evidence (QEMU 11.1.2, virt-8.2, TCG, 2027-01-01)

No kernel emits T0 yet (B06 and V01 are open), so the committed run uses the merged B03 EL0 harness (`integration/el0`, main 2939b99) as a labelled stand-in:

- **Rung 2 (G1) cast**: the harness's full `EL0Q` serial transcript, accepted with grade `pending`. A08 says `boot_failure panic`: B03 prints no `T0 BOOT`, and its planned `KPANIC` line contains "panic".
- **Rung 1 (boot screen) screenshot**: same harness with `-device ramfb`, screendump at `EL0Q KERNEL_ABORT_NEXT`. It shows QEMU's "Guest has not initialized the display (yet)". That is correct, because B03 draws nothing.
- **Negative control**: the rung 2 recording resubmitted for the next round's ticket is `rejected stale_challenge`.

The ledger in `evidence/` is published after use. In a live round the evaluator keeps unconsumed seeds out of the repository until the capture is accepted.

## Limits and open points

- Rung 1 needs V01's T0 transcript. `expect/boot-screen-proposed.json` (BOOT, one launch echoing the challenge, END) is a proposal for the V01 owner. The G3 jq rung needs its transcript from the G3 owner. `rungs.json` has `expect: null` for every rung not yet defined.
- Screen binding rests on the evaluator running the tap. Pixel-level binding, meaning the challenge drawn on screen and matched with V01's font, can follow once V01 mirrors the console.
- QEMU is pinned by the A08 profile (`virt-8.2`, TCG). The QMP socket lives in `/tmp` and is removed after the run.

Original code written for Tirol under the project policy; no external sources imported. Standard library only (Python ≥ 3.10). Uses A08 `qa/runner/t0.py` unchanged.
