# L05-6-2-1 · C06 anonymous mappings

From the repository root, on Linux with Git, Podman, Bash and Python 3.10+:

```sh
D=integration/dynamic/mmap
podman build -t vmtest "$D"
"$D/check.sh" --probe
"$D/check.sh" --regress
"$D/check.sh" --row
```

Each run prints its scratch directory. The first uses one Mach-O and four
case indices plus a kernel mutant. The second runs C06 including B06, then
#370's pthread.py over a fresh #352 baseline. The last builds the pinned
L05 import via I01 and boots the same stdio image before and after wiring.
It requires network access and several GiB of scratch. See work/images for
serial and the trap map. Only the two strict replays are graded. The
diagnostic boot separately checks F02 counters. No Mac reference claim.

## Integration boundary

The checkout stays unchanged. The #384 harness stages C06-1, C01, L06-1
and L05-6 from its pins. B07 and F02 at that pin are byte-identical to
main at b3a71c2a. Two interfaces are missing. B07 Task::space only
borrows immutably, and F02 Vm::new claims a fresh ASID and root. Calling
it on the live task would claim the same ASID twice. Compiling hook.rs
against those public APIs alone fails at Task::split and Vm::attach.
wire.py appends the proposed methods to private build copies under the
disposable C06 kernel. It checks each glue insertion occurs exactly once.
The checkout's normal C06 build is unaffected. Coordinator adoption needs
the B07 and F02 methods and the corresponding C06 hooks.

The task lends its actual address space for run_user. The B01 borrow keeps
both frame pools exclusive until the space returns. Running stores an
erased pointer to the stack-local State only during synchronous EL0 entry
on a single vCPU. SVC and fault callbacks cannot overlap or retain it.
All file, thread and BSD copies see the same updated A06 model. Guest
return clears the pointer before moving State. The C06 binary uses dev
opt-level 1 because unoptimized page-array copies hit the 128 KiB EL1
stack guard. Overflow checks and the guard remain enabled.

F02 owns only the checked vacant 256-page window starting at 0x400000000.
The default base collides with slide A's dyld. Existing frame and slot
limits still apply. Only private anonymous R/W subsets and F02 hint flags
are accepted. No fixed replacement, shared memory, executable mappings
or file mapping. File requests report all 32 flag bits and ENOTSUP.
An exit or fault unmaps the window and checks both the original mapped
page count and F02 stats before B07 destroys the task. A skipped sweep
therefore fails even when final task destruction recovers every frame.

Original Tirol adapter and synthetic assembly. Interface facts and errno
values follow kernel/vmapi and docs/contracts.md. No vendor code, guest
binaries or license changes. The separate libc rebuild uses #384's pins
and existing import policy.
