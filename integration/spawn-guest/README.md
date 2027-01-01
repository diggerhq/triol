# K11-4 · Darwin spawn guest

**Blocked on 5e655906.** The executable reaches C05 binding and faults with
`UNRESOLVED_SYMBOL`. Linking the same object directly with C04 confirms missing
spawn/action/attribute APIs, signal, sigprocmask, getpgrp and waitpid. The smaller
probe reaches EL0 and reports `T0 UNSUPPORTED 1 bsd_244`.

Run from the root with the C06 toolchain (Rust 1.90.0 and aarch64-unknown-none-softfloat,
LLVM clang and ld64.lld 19+, Python 3, QEMU virt-8.2 TCG, Bash and Git).

```sh
integration/spawn-guest/check.sh
integration/spawn-guest/check.sh probe
integration/spawn-guest/control.sh
python3 -m qa.runner.t0 replay integration/spawn-guest/evidence/*.json
```

Both QEMU commands currently return **nonzero**. Each prints a fresh temporary
directory containing the exact images, kernel and A08 record (`run`). Replay
checks the recorded failures. The host control uses committed kernel sources
from HEAD. It runs two extra tests with K11's F06 harness, then reverses the
action slice in that scratch copy. Only the named failure with EBADF counts.
The harness uses the real VFS and process table with its test image loader.
It does not execute a child or test the guest signal path.

## Expected behavior from the brief

The signed arm64 Mach-O at `images/c06prog` has one dependency, libSystem.
The original text stub describes link names only. The guest uses the actual C04
provider. Preserve the signed bytes and SHA-256 for I06. Invoke by full path
as argv[0], without extra arguments or with C06's challenge as argv[1].
The process opens its own image read-only. Its child checks the Mach-O magic
on fd 8 after open(9), dup2(9,8), close(9). The parent checks isolation and
requires a direct EBADF return for dup2 from closed fd 9.

A baseline child observes SIGUSR2 blocked and ignored. The next two require
a group equal to their PID, only SIGUSR1 blocked, and SIGUSR2 reset to default.
The last also requests unknown flag 0x10. The parent waits for each successful
spawn and emits one write only after all checks pass. Expected stdout is

```text
open_dup_close ok
closed_dup EBADF
inherit ok
attributes ok
unknown_flag ok
```

Expect empty stderr and exit 0. No Mac result exists yet. In `guest.json` all
four C06 launches expect the same bytes because libc06 is unused. The separate
probe imports libc06 to preserve C06's negative launches. It asks BSD 244 for
a nonexistent path with no actions and expects ENOENT.

## Remaining dependencies

C06 needs process routing and child execution. The BSD router still rejects
non-null adesc (K11-3-1), and K11 rejects nontrivial signal masks pending K03.
Re-run both images and repeat the reverse-order mutation in the integrated
guest when those interfaces and C04 exports land. No guest or Mac pass is claimed.
