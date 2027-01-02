# Standalone CPU launch

Build the guest with `C05_CPU_FRAMES=1 sh harness/build.sh OUT`. Create OUT
first. Worker and display are independent options. Single-child, catalog
and disk launches cannot use this layout. The default harness keeps its
512 MiB configuration.

Use the separate [CPU-capable host launcher](https://github.com/diggerhq/triol/pull/850) with
`--aliases --verify-signatures --large-store --cpu-frames`. The driver
entry point is `tools/run.py`'s `qemu(out, kernel, timeout, cpu_frames=True)`.
Use the 544 MiB host revision. A 528 MiB frame file is rejected even
for a short descriptor. The final 16 MiB now occupy the previously
unused tail of the last identity block. A full 268 MiB serialized store
uses 17,152 frames, leaving 17,664 for image mappings and startup.
C03 and K08 own signature validation and pre-execution comparisons.
The harness consumes a trusted launch description and checks the signed
and valid status bits, EL0t state, verified flags, frame bounds, unique
physical ownership, page alignment and permissions. It does not verify a
signature over the descriptor or the RAM transport.

## QEMU virt layout

One CPU, 672 MiB from 0x40000000 in 21 identity blocks of 32 MiB.
The commpage and hw.memsize both report this size.

| Physical interval, end exclusive | Use |
| --- | --- |
| 0x40080000–0x47f00000 | EL1 image, BSS and stack, linker checked |
| 0x47f00000–0x48000000 | TLAUNCH0, 128 + 24 bytes per mapping, at most 835,712 bytes |
| 0x48000000–0x6a000000 | 34,816 frames of 16 KiB each, 544 MiB |

EL1 BSS includes the 32 MiB resident demand pool. The sparse 512 MiB VM
window at 0x120000000 uses 16 dedicated leaf tables. Display builds use
a separate 16 MiB EL1 allocation arena including the 800 × 600 × 4 byte
scanout. Unix builds reserve 8 MiB of EL1 stack, otherwise 256 KiB.
The 192 shared table slots cover distinct 64 GiB and 32 MiB buckets,
including kernel and commpage. The root is separate. Each program frame
has a read-only, execute-never kernel identity alias. Existing EL0
mappings admit R, RW or RX only.

For example, 17,091 program and interpreter pages plus a 271,807,752 byte
serialized TST0 store (16,590 pages), 16 stack pages, one handoff and one
pthread page require 33,699 frames. The unmapped guard consumes one extra
host slot. The two commpages are backed by EL1 BSS. A launch that fits
can still exhaust the independent demand pool at runtime.

## Reproduce from runtime/start

```sh
python3 -I tools/run.py --out target/cpu-reference
python3 -u -I tools/cpu_guest.py target/cpu-reference/build /path/to/release/tstart
```

The second command builds a signed fixture with 141 program images plus
the guest interpreter, both slide sets, a read-only store, file-backed
text and zero-fill. It checks guest RAM reporting, table counts, startup
and exit 37. A signed leaf grows only its zero-fill so the packed size
stays fixed at 34,816 and 34,817 requested frames. The full launch must
use the final frame at 0x69ffc000. Descriptor refusals are checked before
EL0. The test exercises memory geometry independently of any application
or its fixup mix. It does not require a platform SDK.
