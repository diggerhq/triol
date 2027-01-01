# C06-1-1

Claimed on worker/C06-1-1 against #370 af14247f. [Brief](https://github.com/diggerhq/triol/blob/94ee88a0/first-wave/next/C06-1-1.md).

## Run from the repository root

```sh
integration/dynamic/threads/check.sh
integration/dynamic/threads/regress.sh
integration/dynamic/check-pthread.sh
```

Use the C06 toolchain and the Git objects pinned by #352 and its pins.json.
The first check links workers.c with those L06 sources unchanged, then
boots the same image on #370, the threaded kernel and the stack mutant.
The second runs C06 (including B06) on an archive of HEAD with the threaded
profile. The third tests the original single-context profile, whose controls
require workq_stack and pthread_blocked.

## Integration boundary

Run stage.py in a disposable #352 stage containing the #370 kernel, before
launch.py. It selects pthread.rs as the guest's K01 adapter and inserts
`pthread::prepare(&mut space, &mut be);` before B07 takes ownership. This
works for both the fixed-address L06 image and C05's normal dynamic launch.
The checkout's default kernel stays single-context. No edits to #352, K01,
L06, or shared manifests. The coordinator can promote the adapter and hook
together when retiring the single-context controls.

K01 dispatch owns registration, creation, wake delivery and termination.
F03 schedules at block and exit only. A07 supplies the integer frame, B08
preserves FP/SIMD, and the switch saves both thread pointers. The worker
that waits checks a local, d8, TPIDR_EL0 and pthread_self after resuming.
A second round exercises released slots. The mutant changes only SP at
creation, so the second worker can detect a shared stack page (exit 71)
before returning through the damaged first stack.

## Limits and origin

Single vCPU, main plus two runnable worker slots. Two default L06 stacks
and one K01 workqueue reservation, each with a 16 KiB guard. B07 has no
mutable space accessor after launch. The pool handles the exact L06
anonymous mapping shape, releases leases separately for stack and pthread_t,
and zeros on reuse. Pages stay mapped until task destruction. The fixed
pool at 0xd00000000 must be free in the controlled layout. The workqueue
uses one full guard page, with subpage padding above it. The raw upcall
tests K01 because pinned L06's workqueue callback deliberately traps.
No timer preemption, general mmap/munmap or full libdispatch claim.

Apache-2.0. Original additions using in-tree K01, F03, A07, B07 and B08
interfaces. Checked copies and staging/build commands adapted from #370
(guest/pthread.rs, tools/pthread.py and check-pthread.sh). ABI constants
from K01 and the pinned L06 internal.h. No external code or binary imports.
