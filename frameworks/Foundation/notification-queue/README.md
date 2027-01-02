# N03-2: NSNotificationQueue core

Original C11 core for `NSNotificationQueue`: PostNow, PostASAP and PostWhenIdle,
coalescing on name and/or sender, `dequeueNotificationsMatching:coalesceMask:`,
per-thread default queues, and mode filtering (including common modes). It
drives posting from run-loop activities through a small hook interface,
`trnq_runloop_ops` in `include/trnq.h`, which N03's engine will provide once
N03-1's observers land. Host tests use a stub loop.

```sh
frameworks/Foundation/notification-queue/check.sh
```

Needs a C11 compiler with pthreads and python3. Builds under ASan/UBSan, runs
the unit checks and `tests/vectors.json` (24 named vectors), TSan where the host
can run it, and two fault builds that must fail named vectors.

## Semantics

| Behaviour | Here |
|---|---|
| PostNow | coalesces, then posts at once if the loop is not running or runs in one of the notification's modes; otherwise dropped |
| PostASAP | posts at the next of beforeTimers, beforeSources, beforeWaiting, afterWaiting, exit whose mode matches |
| PostWhenIdle | posts at beforeWaiting, after that checkpoint's ASAP notifications |
| Order | FIFO within a style; entries queued during a drain wait for the next checkpoint |
| Coalescing | removes matching queued notifications of both styles, then queues the new one at the tail |
| Matching | name by string, sender by identity (nil matches nil); mask 0 matches nothing |
| Modes | default mode when none given; `kCFRunLoopCommonModes` matches the loop's common set at post time; an empty list is refused |
| Threads | a queue posts only on its creating thread's loop; `trnq_queue_default()` is per thread and drops its entries when the thread exits |
| Limits | 4096 pending, 8 modes of at most 63 bytes, names up to 1023 bytes; over a limit returns false |

## Integration (for N03 / N03-1)

Provide `trnq_runloop_ops`: `current` (CFRunLoopGetCurrent), `current_mode`,
`mode_is_common`, `add_observer(rl, activities, fn, ctx)` that fires in every
mode the loop runs (not only common modes), `remove_observer`, `wakeup`. Post
through `trl_center_post` with a one-line adapter (`void *` centre). Set object
hooks to N02 retain/release. N03's `trl_notification_queue_enqueue` trap becomes
a call to `trnq_enqueue` on `trnq_queue_default()`.

## Stubs

- `tests/stub_runloop.c`: deterministic per-thread run loop with observers,
  standing in for N03's engine and N03-1's CFRunLoopObserver (not locked across
  threads, unlike a real loop).
- `tests/nq_driver.c`: recording notification centre standing in for N03's
  `trl_center`; static senders with counted retain/release for N02.

## Unknowns

- Expected vectors are hand-derived from Apple's documentation and the
  behaviour both open implementations describe; no Mac reference was captured.
- Whether macOS keeps the earlier notification instead of the new one when
  coalescing, and whether the replacement keeps the old position.
- Whether PostNow outside its modes is dropped on macOS (it is here).
- Exact activities at which macOS posts ASAP notifications, and whether idle
  posting waits for pending sources.
- Teardown order of the per-thread queue against the thread's run loop at exit.
