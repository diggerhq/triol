# I02-3 · Rung 5 draft

[Claimed assignment](../../first-wave/next/I02-3.md) on `worker/I02-3`.
Worker diagnostics only. The independent evaluator owns grading.

## Reproduce

Linux x86_64, Git, Python 3.10+, Docker and a fresh scratch directory. From the repo root:

```sh
git fetch origin main refs/pull/{364,367,369,371,399,400}/head
integration/rung5/replay.sh /tmp/rung5
# Or reuse an existing, trusted I02 cli/arm64 build:
BUILD=/tmp/i02/build integration/rung5/replay.sh /tmp/rung5-again
# Offline evidence consistency and negative test only:
integration/rung5/check.sh
```

Use full history. Compose checks the ancestry of #364, #367, #369, #371 and #399
in #400 (`eba285fe`), archives those runtime components and L01, and takes
the remaining inputs from base `919d184d`. No merge or edit of a worker tree.
The fresh path uses I02's pinned build with only the Ninja goal list narrowed.
The reused path skips source acquisition and compilation. Both check the final
arm64 providers against I02's install names, dependencies and re-exports.
The store follows dependencies recursively, including cycles, with Tirol's L04
in the kernel slot as in I02-2. The executable bytes are unchanged.

`results/<case>/command.json` holds the exact C05 invocation. A refusal leaves
`launcher.json` and no launch descriptor. A successful preparation also writes
`launch.bin`, `ram.bin` and the C05 QEMU TCG serial capture. These are scratch
outputs. Replay checks fresh input hashes and observations against the draft.
Do not update the draft to make a changed binary pass.

## Reference placeholder

No Mac run. On an authorized arm64 Mac the coordinator can run
`python3 -I integration/rung5/reference.py > /tmp/rung5-native.jsonl`.
This captures native command behavior for the same relative fixture paths,
including hashes, argv, output bytes and exit codes. Native tools have different
bytes from Darling. This is a semantic reference only.

## Worker return · blocked in A12

[PR #430](https://github.com/diggerhq/triol/pull/430) records the result commit.
Only `integration/rung5/` changed. The draft consists of the [failure table](failures.tsv),
[raw C05 responses](draft/observations.json), [load commands](draft/headers.json),
[store order and SHA-256s](draft/images.json) and [control serial](draft/control.txt).

| Input | Expected stdout, exit 0 | Store entries | First refusal |
|---|---|---:|---|
| echo rung-five | rung-five | 40 | /bin/echo, LC_ENCRYPTION_INFO_64 at 1384 |
| ls sample | message | 44 | /bin/ls, same command at 1624 |
| cat sample/message | from rung five | 40 | /bin/cat, same command at 1544 |

All outputs would end in LF. Each executable alone reproduces the full store's
`unsupported/encryption_info`. LLVM 19 also reports cryptid 0 in all three.
[A12](https://github.com/diggerhq/triol/blob/eba285febce5276ae00ac5c0e0ea9f6f7b71e800/runtime/plan/src/macho.rs#L578)
unconditionally flags this metadata. C05 stops on the host before creating
RAM or launching QEMU, so there is no CLI serial, trap, export failure or exit.
The fixture in cases.json describes the intended filesystem. C05's test
kernel has no file or directory service, which these launches never reached.

### Minimal reproduction and controls

From the composed tree with the Linux toolchain and BUILD pointing at the
I02 build directory, this returns 1 even without an interpreter or libraries:

```sh
runtime/start/target/debug/tstart --main /bin/echo --out minimal \
  --image "/bin/echo=$BUILD/src/external/shell_cmds/echo"
```

Removing libSystem alone from echo (39 remaining) gives the same early
refusal. To reach lookup, the separate probe pair uses an original empty
main linked to the same install name. Both use echo's providers. With
Darling libSystem present, A12 refuses re-export 33 (libunwind, byte 3584).
Removing only libSystem, preserving other slides, gives `missing_dylib` for
`/usr/lib/libSystem.B.dylib`. The positive QEMU control uses the same probe
with C05's own fixture libSystem and exits 0 at EL0. The verifier rejects
a fabricated cause for every row. No claim about a graded run.

### Run and next owners

Debian trixie x86_64, LLVM 19.1.7, QEMU 10.0.13 TCG, Rust/Cargo 1.85.1.
I02 at 2e20fd3, 190 submodule pins verified, targeted build succeeded
(72 arm64 Mach-O images). The local build used I02 run.sh with these Ninja
goals appended via a scratch wrapper, equivalent to replay.sh's scratch edit:

```sh
ninja -C /out/build -k 0 -j 16 echo ls cat src/external/libsystem/libSystem.B.dylib src/external/libresolv/libresolv.9.dylib
# From repo root on host
BUILD=/tmp/i02/build integration/rung5/replay.sh /tmp/r5final
integration/rung5/check.sh
python3 policy/provenance/check.py --repo
```

C05 28 steps and L04 23 checks passed. L04 skipped its clang 21 byte comparison.
Local logs live under controls/ in scratch. Original Apache-2.0 support code
and observations only. No third-party sources or binaries included.

Use [I02-2's proposed children](https://github.com/diggerhq/triol/pull/401)
in runtime/plan, I02-2-2 for validated inactive metadata and I02-2-1 for
bounded dependency and image capacity. Then rerun on the landed stack.
I02-3-1 would need a filesystem-capable guest harness for the sample fixture
after launch is unblocked. Coordinator owns scheduling, independent review,
rerun and merge.
