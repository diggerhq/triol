# L16-1-3-1 · Rung 8 draft

Claim for [the brief](../../first-wave/next/L16-1-3-1.md) on
`worker/L16-1-3-1`, limited to this directory. The draft uses E07 and
A08 from main. Only the independent evaluator may grade a recording.

Blocked before Swift guest launch. [L16-1-3](https://github.com/diggerhq/triol/pull/404)
ships source and a vector but no runnable guest. Its executor drops the
Swift job call and its worker probe reports `T0 UNSUPPORTED 1 workq_stack`.

## Reproduce from the repo root

```sh
integration/rung8/check.sh
git fetch origin refs/pull/404/head
integration/rung8/check.sh --swift
```

The default runs three test-only AArch64 ELFs on QEMU virt-8.2 TCG
(Clang, LLD, Python 3.10+, qemu-system-aarch64). The PL011 sender reads
the 16 bytes at 0x41000000. It emits synthetic records for ordered output,
early final output and nonzero exit. E07 labels every bundle as a stand-in.
A fresh ticket must reject the ordered cast and draft verification must
reject the stand-in. Scratch bundles and binaries are temporary.

The optional Swift 6.4.2 Linux check reads Async.swift and vector.json
from commit 2d242d8bc26ad7118ab46040f79bcc234b11c44b with git show.
It compiles the exact source and a temporary copy moving the final print
before the await. See [control output](tests/evidence.txt). Neither control
establishes Swift execution on Tirol. L15-5 at
12e43a2a46ec031f8aba5ddb58a7b94b42a4947b has only main.swift and a vector.

## Once the guest is available

Use a trusted local ledger directory outside Git. Obtain ELF and SHA256
independently from the pinned guest build. Save the issued TICKET at capture
time and supply it independently of the bundle when checking that round.

```sh
python3 -B -m integration.rung8.draft "$OUT" "$SHA256" --capture "$ELF"
python3 -B -m integration.rung8.draft "$OUT" "$SHA256" --verify "$TICKET"
```

Capture issues a new ticket, saves the E07 bundle under OUT/TICKET and
checks it immediately. Offline verification rechecks that same round.
Keep the ledger private. The recorded ELF digest identifies the input
under a trusted runner. It cannot prove what code an untrusted producer ran.

[expect.json](expect.json) is a proposed wire layout pending producer
agreement. It assumes a separate challenge DATA before one DATA per Swift
line, then exit 0 and clean shutdown. The pinned Swift source has no
challenge echo. The guest integration must supply one without modifying
the program. Confirm write boundaries with the producer before capture.
A08 compares exact records. No normalizing, grading or indexing occurs.

Original Apache-2.0 support code. Sources are the project v0 contracts,
E07/A08 APIs and the pinned ticket inputs above. No external code or
binaries included.
