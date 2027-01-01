# integration/dynamic (C06): controlled dynamic execution

C-path rung 3 on the G1 kernel. The B06 kernel glue (A01, B01, A07, B02, B05) plus
B07 (`from_prepared`), B08 (FP/SIMD) and C05 (user-mode startup: C03 loads and binds,
the guest dyld runs initializers, then `main`, then libSystem `_exit`). The program
imports a real guest dylib that is linked against the C04 libSystem, and runs at EL0.

```
integration/dynamic/check.sh        # everything below, then integration/raw/check.sh (~2 min warm)
C06_SKIP_RAW=1 integration/dynamic/check.sh   # without the raw gate
```

## What runs

| Launch | Store | Slides | T0 |
|---|---|---|---|
| 1 | c06prog, libSystem, libc06, dyld | set A | `DATA 1 1 CHALLENGE`, `EXIT 1 37` |
| 2 | same | set B | `DATA 2 1 CHALLENGE`, `EXIT 2 37` |
| 3 | libc06 missing | set A | `FAULT 3 MISSING_DYLIB` |
| 4 | libc06 with one bind moved onto `__TEXT` | set A | `FAULT 4 FIXUP_BOUNDS` |

then `CLEAN 0 0` (`expect/dynamic.json`). The host's 16-byte challenge is passed as
`argv[1]` in hex. `c06prog` masks it, calls `c06_unmask` in libc06 through a bound
pointer, and writes the result through libSystem's `write`. The unmask key comes from
libc06's initializer, so the challenge comes back only if the initializer ran exactly
once. Exit 37 also needs the pid that the initializer read through its own bound
`getpid` to match. The check runs the same ELF twice with two challenges.

A launch that C05 refuses prints `START n` and then `FAULT n <REASON>`. REASON is the
C05/A12 reason, upper-cased (C06's convention, raised with the coordinator). The
refused space is torn down before the next launch.

`tools/diag.py` runs the `diag` build and checks these things independently:

- Every image and every bound value differs between launches 1 and 2.
- Both stream pointers rebase to their respective writable libSystem objects
  at the exact LLVM symbol addresses. All other fixups target executable
  text, including the main program's bind into libc06.
- Every system call comes from libSystem's slid text.
- `getpid` comes before `write`.
- Launches 3 and 4 never became tasks.
- All frames and tables are returned.

## Negative controls (vectors/c06-v0.json)

| Build | Rejected as |
|---|---|
| `neg-with-dylib` | launch 3 runs: `unexpected_record` |
| `neg-good-fixup` | launch 4 runs: `unexpected_record` |
| `neg-no-init` (libc06 without its initializer) | `wrong_challenge` |
| `neg-no-fp` (no B08 `start_task` or `preserve`) | `FAULT 1 UNSUPPORTED`: the compiled code uses SIMD |
| `neg-leak` (refused spaces never destroyed) | `cleanup_delta`, `CLEAN 2 0` |
| `diag` | `untyped_output` |
| `diag,neg-same-slide` | diag.py: launches 1 and 2 share addresses |

## Layout

- `kernel/`: the QEMU kernel (standalone Cargo workspace). `src/guest.rs` starts
  from integration/raw and adds a bump heap, a `HwSink` that builds B01 tables for
  C05's A06 maps, the guest store and the launch order.
- `fixtures/`: original C sources and `build.sh`. The images go into `build/`
  and are never committed. LLVM versions differ between hosts, so the check is
  behavioural and does not pin hashes; check.sh prints the hashes in its log.
- `tools/malform.py`: makes the malformed-fixup library by moving its one classic
  bind onto `__TEXT`.

## Stubs

C04 links the stack protector into libSystem with `build-protected.sh`.
C05's `launch_protected` locates the slid guard word after fixups and
checks its alignment, writable segment, zero initial state and readback.
Before task publication, C06 supplies K10 with RNDR when FEAT_RNG is present.
The `neg-no-entropy` control requires a T0 refusal before EL0 entry.
The shared path never prints guard values or consumes test descriptor fields.

The extra `tools/protected.py` runs compile `fixtures/protected.c` with
`-fstack-protector-all` and embed it in the same diagnostic kernel. Each
caller must import `___udivti3` and verify the quotient and remainder of
(2^128 − 2) / 3 at both slides. Each slide must reach READY after the dylib initializer and observe a nonzero
guard. Both paths write READY to stdout and ERR to stderr. A normal return reaches POST and exits 37. A damaged saved guard
must emit DAMAGED and exit 127 from the slid failure handler before POST.
The check also requires both loader refusals and clean teardown. It uses
the shared C05 launch path without the standalone test wrapper.

## Default SIGABRT

The diagnostic build runs a compiled caller on both slides. The grader
requires a kernel signal record at the slid kill SVC, signal 6, no exit
or stream output, clean teardown and a third launch exiting 37. It checks
wrong targets, signals and modes, exit 134, a breakpoint, an ordinary
return and a provider without the export. The signal record is specific
to this diagnostic check. The original T0 runner and C06 gate are unchanged.

## Read-only files

Each launch gets a fresh F01 descriptor table over the guest VFS.
Only live console writes fall through to B02. The single running task
owns the VFS borrow until teardown, including signal and fault paths.
A live open description after teardown fails the run. The
[file adapter suite](../../runtime/file-io/README.md) enables the
file-fixture feature to seed public bytes once per boot.

## Limits

- One task at a time. Both positive launches are the same program under two slide
  sets. FP is preserved for a single task (B08); thread switching is F03.
- The kernel has a 4 MiB bump heap that never reuses memory apart from the last
  block. The four launches peak at about 1.5 MiB.
- This result needs no Mac and cannot certify Mac parity.

### C06-1 thread startup

Mach selector -27 is `thread_self_trap` (port result, no arguments), per
[Apple XNU syscall table](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/kern/syscall_sw.c#L133)
entry 27. Interface fact only, no source imported. At L06 af357169,
`__pthread_init` tests the BSD 366 return mask (0x4000001e required)
and the registration copyout (TSD offset 224). `U_KERNEL_FEATURES` is
its failure breakpoint, not a commpage address. K01 supplies the word.

Run `integration/dynamic/check-pthread.sh` from the repository root with
the C06 tools, llvm-nm and Git access to #352's pins. It runs the unchanged
`runtime/libc-guest/check.sh --smoke` first. That script archives its own
base and requires a Mach rejection. Its thread probe ends in an unconditional
breakpoint. It never issues either BSD call. The second stage replays the
same probe and runs a separate guest linked with pinned L06's actual
`__pthread_init` through #352's launcher. Only the disposable C06 kernel
changes between baseline, positive and missing-366 runs. See
[pinned run output](pthread-evidence.txt). No Darling libc build or claim
about the separate allocation-table dependency is implied.

K01's selector table handles BSD 360, 361, 366, 367, 368, 372, 515, 516
and 544. Other selectors fall through on NotMine. C06 has one F03 slot,
K01's provisional thread ports and fixed mappings. A second thread gets
ENOMEM, a blocking wait stops with pthread_blocked, and requests needing
a worker stack report workq_stack. The last thread's termination exits
with status zero and the task teardown reclaims the whole space.
