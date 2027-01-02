# runtime/dispatch — R02 libdispatch (Tirol-original subset)

`libdispatch.dylib` for Tirol: the Darwin Grand Central Dispatch API (names, signatures,
constants and labels as interface facts) implemented from scratch over K01's workqueue
pool and ulock calls. Apache-2.0, original code (PROVENANCE.json).

Upstream libdispatch (Apple or swift-corelibs) cannot be built for the target yet: the
runtime has no libc, dyld or SDK, K04/L06/L09 are unmerged, and A11 forbids importing
external source until review. This is the first slice; importing upstream is proposed as a
child once a libc exists.

## What works

| Area | Entry points |
|---|---|
| Queues | `dispatch_queue_create` (serial, `DISPATCH_QUEUE_CONCURRENT`), `dispatch_async[_f]`, `dispatch_sync[_f]`, `dispatch_barrier_async[_f]`, `dispatch_barrier_sync[_f]`, `dispatch_queue_get_label`, `dispatch_set_target_queue` (to a global queue), `dispatch_queue_set_specific` / `get_specific`, `dispatch_get_specific` |
| Global queues | `dispatch_get_global_queue` for every QoS class and legacy priority, Darwin labels (`com.apple.root.default-qos`, ...) |
| Main queue | `dispatch_get_main_queue`, `dispatch_main` (items run on the main thread, in order) |
| Objects | `dispatch_retain` / `release`, `get_context` / `set_context`, `set_finalizer_f`, `suspend` / `resume`, `activate` |
| Groups | `create`, `enter` / `leave`, `async[_f]`, `notify[_f]`, `wait` (NOW or FOREVER) |
| Semaphores | `create`, `signal`, `wait` (NOW or FOREVER) |
| Once, apply | `dispatch_once[_f]`, `dispatch_apply[_f]` (caller plus two helpers) |
| Time | `dispatch_time(DISPATCH_TIME_NOW, 0)`, `DISPATCH_TIME_FOREVER` |

## Design

Every queue is a FIFO of continuations. A serial queue hands out one item at a time; a
concurrent queue hands out any number of non-barrier items, and a barrier waits for them to
drain and runs alone. Runnable work goes to one of six root queues; each root push asks for
a workqueue thread with `_pthread_workqueue_addthreads` (K01 `workq_kernreturn`
`WQOPS_QUEUE_REQTHREADS`), at most 8 requests outstanding. A workqueue thread enters the
library's worker function, drains the roots highest QoS first and returns to the kernel
(`WQOPS_THREAD_RETURN`), which parks or reuses it. `dispatch_sync` hands the caller the
queue and runs the item on the caller's thread. The main queue is drained only by
`dispatch_main` on the main thread, woken through a ulock word (Darwin uses a Mach port).
All blocking is `ulock_wait` / `ulock_wake` without timeouts. The current queue lives in
TSD slot 20 (`__PTK_LIBDISPATCH_KEY0`), the offset given to `bsdthread_register`.

Kernel interfaces touched are recorded in `vectors/interfaces.json`; `tools/run.py` checks
the dylib's exports (45) and imports (6: `_pthread_workqueue_init`,
`_pthread_workqueue_addthreads`, `calloc`, `free`, `_Block_copy`, `_Block_release`) against it.

## Unsupported (trap `brk #0x5202`, reported `UNSUPPORTED dispatch:<name>`)

`dispatch_after[_f]` and `dispatch_time` with a delta (no clock or timers until K04),
timed waits (K01 refuses timed ulock waits), every `dispatch_source_*` (K04 kevent),
`dispatch_set_target_queue` to a non-global queue (queue hierarchies), queue attributes
other than concurrent, global-queue flags, and any unexpected kernel error. Workloops,
`dispatch_io`, `dispatch_data`, `dispatch_block_create` and QoS overrides are not declared.
Client bugs (over-release, unbalanced `group_leave`, over-resume, releasing a suspended
queue or a semaphore in use, `dispatch_sync` onto the current serial queue) trap
`brk #0x5203`, reported `CRASH dispatch:<reason>`, as Darwin's client crashes.

## Stubs (test configuration only, `tests/stubs/`)

Statically linked into each guest program because their owners are not on main:

- `pthread.c` — L06's workqueue glue: `bsdthread_register` with a wqthread entry,
  `_pthread_workqueue_init` (`workq_open`), `_pthread_workqueue_addthreads`, and the
  `_tirol_wqthread` upcall (sets TSD slots 0/3, calls the worker, `WQOPS_THREAD_RETURN`).
- `malloc.c` — L07: power-of-two classes over a 4 MiB static pool.
- `blocks.c` — L09: `_Block_copy` / `_Block_release` / `_Block_object_assign` / `_dispose`
  and the `_NSConcrete*Block` isas, from the clang Blocks ABI document.
- `crt.c` — dyld/libSystem: program header, `_start`, `write`, `exit`, `memset`, `memcpy`,
  and a `printf` subset.

## Evidence

`check.sh` (CI row: `- { name: "R02 runtime/dispatch QEMU", run: "runtime/dispatch/check.sh", apt: "clang" }`):

1. Builds the Mach-O dylib (`ld64.lld`, `-undefined dynamic_lookup`) and checks exports and
   imports against `vectors/interfaces.json`.
2. Runs 14 original tests, named after upstream libdispatch's (`dispatch_queue`,
   `dispatch_concur`, `dispatch_group`, `dispatch_sema`, `dispatch_apply`,
   `dispatch_barrier`, `dispatch_suspend`, `dispatch_sync`, `dispatch_main`,
   `dispatch_context`, `dispatch_blocks`, `dispatch_once`, `unsupported_after`,
   `crash_group_leave`), each over 100 seeds of preemption on the QEMU guest (`qemu/`,
   K01 `Process::dispatch` on F03/F04 stubs, pool cap 4), comparing every seed's output
   with `vectors/<test>.expected` and its end code.
3. Negative control: the guest built with `--features wq-one` (pool cap 1) must deadlock
   `dispatch_concur` (three items that rendezvous): it prints `ALL_BLOCKED` and times out.
4. Mutant control: `tools/run.py --mutant no-barrier-wait` builds the library from a copy
   of `src/` whose `pump()` no longer waits for running items before a barrier, and
   `dispatch_barrier` must fail (`FAIL line ...: violations == 0`) in at least one seed.
   The guest switches threads only at a call, so the test's readers and writers call
   `sched_yield` (Mach trap `swtch_pri`, which the guest honours half the time; stand-in in
   `tests/stubs/crt.c`) inside the windows whose overlap they check.

The tests build unchanged against the macOS SDK (`clang -fblocks tests/<t>.c`), so the same
vectors can be compared on a Mac; that run is a child job (no Mac in this ticket). Expected
divergences on a Mac: `unsupported_after` runs instead of trapping, and the crash test dies
with SIGTRAP.

Local runs where clang lacks its builtin headers: `R02_CLANG_RESOURCE=<clang>/lib/clang/19`.
