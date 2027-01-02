# L05-6 · Static libc guest

**Blocked before main.** The QEMU launch works, including B07's initial TSD and
B08 FP/SIMD. C06 does not service L06's thread initialization calls. The
separate libc-only diagnostic faults on the missing platform allocation table.
See [evidence](evidence.txt). This is a source-built test profile, not G2.

## Run

From the repo root on Linux with Git, Python 3.10+, Rust 1.90.0 (rustup target
`aarch64-unknown-none-softfloat`) and QEMU system ARM supporting virt-8.2:

```sh
runtime/libc-guest/check.sh --smoke
WORK=$(mktemp -d)
WORK="$WORK" runtime/libc-guest/check.sh
```

The smoke test checks real EL0 exit, a named breakpoint, the minimal Mach -27
failure and grader controls. The full command additionally needs rootless
Podman and network for the pinned workers and L05's upstream build. Reuse the
same WORK to rerun after the L05 build completes. Use a new directory for a
clean rebuild. Pinning covers source, not the moving Debian package mirror.

The command stages all dependencies under WORK. L05 checks the import lock
and builds the dylib using its own overlay and Debian trixie image. images.py
archives exactly the 593 object inputs of Ninja's final system_c link.
The L07 archive precedes libc to resolve their shared reallocf definition.
L06 supplies memset and unfair locks. L04 generates the syscall objects, with
its own unsupported paths intact. A provisional link inventories unresolved
imports. The final executable links without dynamic lookup or imported dylibs.
Each missing symbol gets a distinct 4096-byte slot in a deliberately unmapped
segment, so calls and data reads fault. These offsets are symbol identifiers.
Every guest mapping uses 16 KiB pages. Fault handling reports the Mach-O name
from the slot, never from guest stdout. A missing atfork callback must break
each link. The snprintf mutant uses L05-3's negative implementation ahead of
the libc archive.

launch.py specializes a disposable copy of the pinned C06 kernel. It replaces
dynamic preparation with fixed segment mappings, a guarded stack and B07
launch. The native ELF kernel still handles the traps, file calls, signals and
teardown. The first two input bytes select an embedded case. Startup calls
L06 then the real L05 initializer with version 2 callbacks and ProgramVars.
Only the diagnostic omits L06. Its result cannot satisfy the gate.

## Grading

The pinned runners use one TSV row in memory per launch instead of opening
the input file. Their operation and expectation logic is unchanged. The
strings provider also exposes the Darwin ABI functions. C01 uses the original
source, embedded argv and captured stdout, stderr and exit/signal references.
C01 filesystem fixtures and stdin are not yet provisioned. The grader strips
one startup marker on fd 2 and compares exact probe bytes. Vector grades
use the pinned expectations and record host status alongside each result
(glibc trixie for stdio, glibc+libbsd for strings). Host divergences never
excuse a guest failure. The first pre-main failure stops that suite, leaving
unrun cases blocked. Full check exits nonzero on unsupported calls, faults,
missing output, mismatched rows or a mutant that fails to show 3:123 vs 5:123.

WORK/images contains the link diagnostics (*.negative), trap maps (*.json),
serial logs (*-N.log) and per-case results (*.report.json). No compiled images
or imported sources are distributed. The smoke fixtures and harness are
original Apache-2.0 code. Upstream inputs retain the provenance and licenses
recorded by their pinned workers.
