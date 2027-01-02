# H04 — one GUI path (desktop/frameworks)

Speculative start: H04 needs G2, which isn't done (see Stubs). This directory holds the import inventory for one app, the proposed child tickets and a grading harness. No framework code lives here yet.

## App

**TextMate 2.0.23** (GPL-3.0-or-later, corpus id `textmate` in E01's `research/v2-targets`, sha256 pinned in `app.json` and checked against E01's pin). It's a plain document editor with no Swift, no SwiftUI and no Metal, and its own frameworks are linked statically, so the launch image links only 24 system libraries. Every editor in the corpus imports WebKit. TextMate uses WebKit only for its HTML output window, so a load-time stub (H04-6) is enough for the workflow.

The licence is copyleft, not the permissive licence the brief prefers. Policy allows it (GPL- prefix). We neither commit nor redistribute its bytes: archives stay in `$TIROL_V2_CACHE`. Rejected: MacVim (Vim licence still pending in E01), FSNotes and MarkEdit (SwiftUI).

## Run

```
./check.sh --offline   # 19 unit tests + negative controls + tirol target report
./check.sh             # also fetch the pinned archive via E01, read it with both
                       # readers, and require inventory/textmate.json byte-identical
```

The default mode needs tar with bzip2, plus llvm-nm and llvm-objdump from LLVM 19 (same as E01), and network access.

## Import inventory (`inventory/textmate.json`)

The launch image makes 1059 imports, routed by `routing.json` to 52 tickets, from 24 linked libraries and 3490 selectors (only the count and sha256 are committed). On-demand images are routed too. An import with no rule is rejected (`UNROUTED`), and a rule naming a ticket that's neither in `planning/tasks.json` nor in `children.json` is rejected (`UNKNOWN_TICKET`).

| group | tickets (imports) |
|---|---|
| objc dispatch | R01 37, R02 29, L09 6 |
| foundation | R03 104, N02 76, N06 36, N04 27, N03 12, N07 11, … |
| appkit | U11 64, U01 40, U10 31, U03 22, H04-1 17, U05 15, … |
| text | U04 27, Q03 21 |
| compositor | Q01 35, Q02 16, M03 9, U01 7, X04 5 |
| libsystem / other | L05 91, L08 81, L04 44, N09 29, S02 25, … |

## Proposed child tickets (`children.json`)

These are gaps no v2 ticket covers. Each has its own owned path, needs, a positive check and a negative check.

- H04-1 Apple Events for open-documents and quit
- H04-2 AddressBook me-card subset
- H04-3 User notifications to the Tirol shell
- H04-4 Touch Bar and Quick Look panel presence (absent hardware)
- H04-5 libz and libiconv at their Apple install names
- H04-6 WebKit load-time presence until W01
- H04-7 Carbon Resource Manager and FSRef read subset (on-demand images only)

## Gates

`imports.py` derives Metal, SwiftUI and hardware acceleration from the observed libraries and symbols. For TextMate all three are **not required**. A test shows that a single Metal import flips both the Metal gate and the acceleration gate.

## VM and display

QEMU `virt` arm64 under TCG with software graphics only (no virgl or Venus). The app renders through X01's compositor (`desktop/compositor`, PR #68). Today X01 scans out to ramfb; later it will use M01's virtio-gpu 2D scanout. The X03 shell is ours (original), X04 handles input and X02 is the window protocol. No second display stack.

## Harness (`tools/harness.py`)

The workflow is: launch, type `Hello, Tirol\n`, save `h04.txt`, quit, reopen through open-documents, quit. The grader checks the facts the workflow implies, then compares against the Mac reference.

| verdict | when |
|---|---|
| pass | guest run, pinned app sha, matches a recorded Mac reference |
| fail | contradicts the workflow or the reference, or the app sha is wrong |
| unsupported | a step trapped T0 |
| blocked | not a guest run, reference not recorded, or sysroot or display path missing |
| flaky | repeats disagree |

`--target tirol` reports its first blocking cause. Today that is: the sysroot lacks 24 of 24 install names, first AddressBook (H04-2). `--target model` runs `tests/model_editor.py`, a fake editor used as the **negative control**. It's never a guest run, so it can't pass, and its mutations (drop-key, stale-reopen, bad-exit, trap, flaky) must each grade as fail, unsupported or flaky.

## Stubs

- **G2** (needs C07 and a Mac): not done. H04 started speculatively by coordinator decision.
- **Mac reference** `reference/mac.json`: `pending`. No authorized reference Mac exists (E02 / A09). Until one is recorded, no run can pass.
- **X01** compositor: PR #68, not merged. **M01** virtio-gpu: not started. **X02/X03/X04**: not started.
- **Z01** system image and `tirol run`: absent, so there's no guest runner yet, and `--target tirol` stops at the sysroot check.
