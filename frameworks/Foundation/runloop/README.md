# N03 Foundation/runloop

Run loop, timers, threads, locks, notifications and operation queues for
Tirol's Foundation, as a C11 + pthreads library (`include/trl.h`) that the
Objective-C surface will sit on once N02 (core objects) and R02 (dispatch)
land.

## Check

```sh
./check.sh            # unit checks, 50 graded traces, two negative controls
N03_RUNS=200 ./check.sh
N03_SCALE=3 ./check.sh  # slower clock for loaded machines
```

Needs `cc` (gcc or clang with ASan/UBSan) and `python3`. About 20 s.

## What it models

- Modes and common modes (`{default}` in a Foundation-only process); a
  source added to common modes follows every mode later made common.
- Each pass: perform requests, then the main dispatch queue (main loop, common
  mode only), then due timers by fire date. Repeating timers skip missed fires
  and stay on their original grid.
- `performSelector:` afterDelay (default mode), onThread / onMainThread
  (common modes by default, wait, same-thread-wait runs inline), cancel.
- NSThread (including adopted foreign threads), NSLock, NSRecursiveLock,
  NSCondition, NSConditionLock.
- NSNotificationCenter: synchronous, registration order, queue observers.
- NSOperation / NSOperationQueue: dependencies, priorities, cancel, width,
  suspend, wait, the main queue over dispatch's main queue.

Entry points not built yet trap with `T0 UNSUPPORTED 0 rl_<name>` on stderr
and abort: run loop ports and observers, `CFRunLoopPerformBlock`,
NSNotificationQueue, the distributed center, thread stack size, operation QoS.

## Evidence

`tests/rl_trace.c` mixes timers in default, tracking and common modes with
operations, main-queue blocks, cross-thread performs and notifications.
`tests/grade.py` compares each run with `tests/expected/rl_trace.txt` and,
independently, checks that no event ran in a mode it was not scheduled for.
The fault build (`-DTRL_FAULT_IGNORE_MODES`) must be rejected.

The reference trace is hand-derived. `tests/mac/` holds the same program for a
reference Mac; it has not been run.

## Stubs (tests only)

- `tests/stub_core.*` stands in for N02: retain/release counting objects.
- `tests/stub_dispatch.*` stands in for R02: the main dispatch queue.
