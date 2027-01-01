# integration/languages (F08-5): gofmt through the dynamic path

**Status: gofmt reaches named T0 refusals past F08-1. No case completes yet, so the
host-oracle and Mac columns are not run.** This runs F08's pinned go1.27.4 `gofmt`
(`runtime/languages/go/gofmt.pin.json`, sha256 `c12f60a5…b557b10b`, built from the
official archive into `build/`, never in Git) on C06's controlled dynamic path under
QEMU, with F08-4's TSD launch. It records where the guest stops and routes it.

```
integration/languages/check.sh      # ~3 min warm; logs in build/logs/
```

## What runs

One kernel, three launches, then `CLEAN` (`expect/gofmt.json`):

| Launch | F08 case | Store | T0 today | Route |
|---|---|---|---|---|
| 1 | `format_ok` (`gofmt ok.go`) | gofmt, C04 libSystem, C05 dyld: what Tirol ships | `FAULT 1 MISSING_DYLIB` (`/usr/lib/libresolv.9.dylib`) | F08-2 |
| 2 | `format_ok` | as 1 plus an empty libresolv stand-in (**stub**) | `FAULT 2 REBASE_TARGET_OUTSIDE_IMAGE` (target `0x1002bd4a8`) | F08-1a |
| 3 | `syntax_error` (`gofmt bad.go`) | as 2 | same as 2 | F08-1a |

then `T0 CLEAN 0 0`, `T0 END`. Launch 1 is the first guest divergence with the store
Tirol has. Launches 2 and 3 only probe past it. `0x1002bd4a8` is one past the end of
gofmt's `__DATA` (0x100280000 + 0x3d4a8), which A12's half-open `segment_of_va` refuses.
This is the same result F08-1 found on the host, now seen in the guest.

The path is C06's, copied from `integration/dynamic/kernel`:

- C05 `launch_protected` loads and plans the images (C03, A12).
- B07/F08-4 `launch` maps a zeroed TSD page at `0x7fff_ffe0_0000`.
- `arch::install` sets TPIDRRO_EL0 and CNTKCTL_EL1 before `run_user`.
- B08 handles FP/SIMD and B02 handles calls.
- The F08 case files are seeded once into the F01 VFS cwd.

No launch reaches EL0 yet, so F08-4's TSD is wired in but not yet exercised by gofmt.

## Comparison (`tools/compare.py`)

Each launch in `vectors/f08-5-v0.json` has an `expect`:

- `"oracle"`: the launch must end `T0 EXIT`. Its fd 1 and fd 2 DATA bytes, concatenated,
  and its exit status must equal the case in `runtime/languages/tests/cases/cases.json`
  byte for byte. The same check applies to the Mac column once
  `runtime/languages/reference/gofmt.mac.json` is filled in. While that file is a stub,
  the column reads `pending`.
- `{"fault": R}`: the launch must end `T0 FAULT n R` with no data. A run that gets
  further also fails. When a divergence moves, update the vector on purpose and route
  the new one.

## Evidence and negative controls

| Control | Rejected as |
|---|---|
| runtime/plan from `main` (no F08-1) | T0 runner: `wrong_status got 'T0 FAULT 1 MALFORMED'` (run by hand, see PR) |
| `neg-truncated` (store holds half the subject) | T0 runner: `wrong_status got 'T0 FAULT 1 MALFORMED'` |
| subject with one flipped byte | hash gate: not the F08 pin |
| comparator, synthetic transcripts (`tests/compare_test.py`) | wrong observed stdout/stderr/exit, wrong expected stdout or exit in the oracle, swapped streams, a differing Mac column, a signal, a moved divergence, a launch that ran instead of faulting, a missing launch, a PANIC, records after a launch ended |

`tools/diag.py` runs the `diag` build. It checks each launch's C05 refusal detail (the
missing path and the rebase target) and clean teardown.

Diagnostic only, not in the check: with A12 temporarily allowing a one-past-end rebase
target (uncommitted, reverted), the next refusal for launches 2 and 3 is
`UNRESOLVED_SYMBOL` `_kill in flat namespace`. That is the first of F08's 64 imports that
C04 does not export (`runtime/languages/go/routes.json`, R3 signals and the rest).

## Stubs

- `fixtures/resolv-stub.c`: an empty libresolv.9 so that launches 2 and 3 can probe past
  launch 1. gofmt binds nothing from libresolv. F08-2 owns the real answer.
- Built on the open branches `worker/F08-1` (#181) and `worker/F08-4` (#180). The merge
  waits on both.

## Limits

- No case completes, so no byte comparison against the oracle has run on guest output.
  The comparator is exercised only with synthetic transcripts.
- Sizes differ from C06:
  - 64 MiB heap carved from free RAM (gofmt is copied into each launch's store).
  - `SLOTS` and `USER_FRAMES` raised to 1024.
  - 1 MiB EL1 stack, because `AddressSpace<1024>` overflowed C06's 128 KiB stack.
- This needs no Mac and cannot certify Mac parity.
