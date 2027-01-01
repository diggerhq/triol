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
the dylib's 55 exports, symbol kinds and 12 imports against it and the expected data set.

## Swift concurrency (L16-1-2)

[Swift 6.4.4 DispatchGlobalExecutor.cpp](https://github.com/swiftlang/swift/blob/92e53ed5986fdf5c873876b5fb2ea6e0e4143eda/stdlib/public/Concurrency/DispatchGlobalExecutor.cpp)
declares and calls `dispatch_async_swift_job` on Darwin from macOS 12.
It stores the executor queue in the job before submission. The enqueuer keeps
the job alive. R02 enqueues an ordinary continuation and calls the job's
[metadata](https://github.com/swiftlang/swift/blob/92e53ed5986fdf5c873876b5fb2ea6e0e4143eda/include/swift/ABI/Metadata.h)
invoke slot at byte 48 with null context and zero flags (arm64, ObjC interop,
no pointer authentication). QoS comes from the queue. The cooperative probe
(flag 4) returns null so Swift selects its normal global queue.

The matching swift-corelibs-libdispatch tag (024805abec6daa9cdda569fd736b9c7686dfd735)
has no Swift job declarations. Apple libdispatch
[queue_private.h](https://github.com/apple-oss-distributions/libdispatch/blob/41962361ffb78a76f7ee488cd052eb0bc5c767118bf9/private/queue_private.h)
also declares `dispatch_swift_job_should_yield` (false on noncooperative R02).
`dispatch_enqueue_swift_job` appears only in a comment.
[swift_concurrency_private.h](https://github.com/apple-oss-distributions/libdispatch/blob/41962361ffb78a76f7ee488cd052eb0bc5c767118bf9/private/swift_concurrency_private.h)
declares `dispatch_verify_current_queue_4swiftonly`. It and `dispatch_assert_queue$V2`
check current queue, root target, main thread and same-thread sync frames.
Cross-thread sync ancestry and lock QoS overrides are outside this slice.

`voucher_adopt` transfers ownership in and out of TSD slot 21.
`voucher_copy` retains an opaque OS object. No Mach port adoption, automatic
propagation to new continuations or thread-exit destructor. Slot 22 holds
the synchronous caller chain. These slots are local to this R02 profile.

Configure a timer before activation with interval DISPATCH_TIME_FOREVER.
Each pending deadline occupies a worker during sleep, then submits the
handler to the target. Wall deadlines use negative nanoseconds and Swift
uptime/continuous deadlines use 24 MHz ticks. Leeway adds no delay.
Finite intervals, rearming, suspension and other source types trap. A missing
handler triggers the explicit R02 client diagnostic `timer_missing_handler`.
This bounded test profile can starve workers under timer load. Production
scheduling needs K04. The guest clock advances only on test nanosleep.

After `./check.sh`, run `tools/job.sh` with L16-1 commit 39a9b3a4f6 available
locally. It checks the pinned probe hash, links directly to the dylib, checks
the import and repeats after hiding just the job symbol. See [return](L16-1-2.md).

## Unsupported (trap `brk #0x5202`, reported `UNSUPPORTED dispatch:<name>`)

`dispatch_after[_f]` and `dispatch_time` with a delta (no clock or timers until K04),
timed waits (K01 refuses timed ulock waits), sources beyond the one-shot subset,
`dispatch_set_target_queue` to a non-global queue (queue hierarchies), queue attributes
other than concurrent, global-queue flags except 4, and any unexpected kernel error. Workloops,
`dispatch_io`, `dispatch_data`, `dispatch_block_create` and QoS overrides are not declared.
Client bugs (over-release, unbalanced `group_leave`, over-resume, releasing a suspended
queue or a semaphore in use, `dispatch_sync` onto the current serial queue) trap
`brk #0x5203`, reported `CRASH dispatch:<reason>`, as Darwin's client crashes.

## Stubs (test configuration only, `tests/stubs/`)

Statically linked into each guest program for the isolated guest profile:

- `clock.c` supplies deterministic realtime, uptime, continuous time and sleep.
- `voucher.c` supplies OS object reference counting. The pthread stub also identifies main.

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
2. Runs four L16 tests (Swift job and voucher, timer, wrong queue, missing handler) plus 14 original tests, named after upstream libdispatch's (`dispatch_queue`,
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

The original 14 tests build unchanged against the macOS SDK (`clang -fblocks tests/<t>.c`), so the same
vectors can be compared on a Mac; that run is a child job (no Mac in this ticket). Expected
divergences on a Mac: `unsupported_after` runs instead of trapping, and the crash test dies
with SIGTRAP.

Local runs where clang lacks its builtin headers: `R02_CLANG_RESOURCE=<clang>/lib/clang/19`.
