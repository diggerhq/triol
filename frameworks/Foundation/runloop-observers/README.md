# N03-1 — Run loop observers and perform blocks

CFRunLoopObserver and CFRunLoopPerformBlock as a C module (`trlo`) over N03's
`trl.h` engine. No mach ports: port and mach sources stay with R02.

## Layout

- `include/trlo.h`: public API. Observers (`trlo_observer_create`,
  `_with_handler`, add/remove/contains, invalidate, order, repeats) and
  perform blocks (`trlo_perform_block`, `trlo_perform_fn`) with mode sets.
- `include/trlo_engine.h`: the four hooks the engine calls: notify, do_blocks,
  mode_has_blocks and runloop_freed.
- `src/trlo.c`: the implementation. It builds as plain C11 without blocks, in
  which case only the function API is present.
- `engine/n03/`: N03's `frameworks/Foundation/runloop` at worker/N03 6bf3b23,
  copied verbatim (tests/mac omitted) and **never edited here**.
- `engine/hooks.patch`: the merge proposal for N03. `check.sh` applies it to a
  temp copy. It:
  - calls the hooks and restructures `run_in_mode` into CF's pass shape;
  - forwards `trl_runloop_add_observer`/`trl_runloop_perform_block` (which
    used to trap) to trlo and drops the matching two trap cases from N03's
    `test_main.c`;
  - makes a queued block keep a mode non-empty.
- `tests/trace.c`, `tests/expected/trace.txt` (hand-derived, 28 lines),
  `tests/grade.py`: the frozen trace and its grader.
- `tests/unit.c`: unit checks.

## Pass order (patched engine)

```
entry
loop:
  beforeTimers, beforeSources, blocks
  perform requests (then blocks, if any ran)
  if nothing handled, not a poll (seconds > 0) and mode not empty:
    beforeWaiting, sleep, afterWaiting
  main queue (common modes only), due timers, blocks
  return: handled source (if asked) > timed out > stopped > mode empty
exit
```

Observers run in (order, then add order). Non-repeating observers are
invalidated after their callout. An observer invalidated mid-sequence is
skipped. An observer whose callout is still running is not re-entered. Blocks
run FIFO in the pass whose mode is in their set (common modes included).
Blocks for other modes keep their place ahead of newer ones.

## Run

```sh
frameworks/Foundation/runloop-observers/check.sh
# env: CC (default clang), N03_1_RUNS (50), N03_1_WAKE_BOUND_MS (50)
```

Needs clang with `-fblocks`, `libBlocksRuntime`, the clang ASan runtime and
`patch`. On Debian trixie that is `clang libclang-rt-19-dev
libblocksruntime-dev` plus build-essential.

Stated wake bound: a block queued from another thread and followed by
`trl_runloop_wakeup` runs within **50 ms** on the sleeping loop. Observed on
the host: max 0.8 ms and mean under 0.1 ms over 50 ASan runs.

## Deviations and stubs

- As in CF, `trlo_perform_block` does not wake the loop: call
  `trl_runloop_wakeup`. Also as in CF, a block is not a handled source, so
  `returnAfterSourceHandled` does not return for it.
- A mode with no sources, timers or blocks ends the run without sleeping
  (N03's existing rule). Observers alone do not keep a mode alive.
- Blocks come from libBlocksRuntime (clang `-fblocks`), standing in for L09.
- The engine is pinned at N03 6bf3b23 until N03 lands. N03's `stub_core` and
  `stub_dispatch` are used unchanged.

## Unknowns

- The expected trace is hand-derived and has not been observed on a Mac.
- CF's exact nuances around when it sleeps after a poll and when it exits are
  reasoned from swift-corelibs-foundation behaviour, not measured.
- N03's own trace is timing-bound (U = 10 ms). Under ASan it diverged in 8 of
  200 runs on the pristine engine and 9 of 200 on the patched one, with op1/op2
  late against timerA. `check.sh` runs it at `N03_SCALE=4` (about 1 in 150
  runs still diverges), reruns a diverging run once and prints the rerun
  count. Proposed as N03's fix: child N03-1-1.
- N03's own opqueue check (`test_main.c:413`, cancel before start) failed once
  in four host runs. That check is outside this patch.
