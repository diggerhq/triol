# R02-1 Linux dispatch QA

Run `qa/dispatch/check.sh` from the repository root on Linux with Bash, Git,
Python 3, Clang, pthreads and libblocksruntime-dev. A shallow checkout needs
access to origin once to fetch the pinned #235 commit. All builds use a
temporary Git archive. No runtime files in the worktree are used or modified.

Use `qa/dispatch/check.sh --seed 1 --strict` for one full-conformance probe.
Default runs seeds 1 through 100 in fresh processes. Each seed selects an
overlap width of 2–5 and a distinct FIFO/apply count, reproducible independently
of Linux scheduling. Each process has a ten-second deadline. The JSON report
counts unsupported probes separately. Default tolerates only the three known
trap IDs on their respective probes. Strict fails on any unsupported result.

## What the counts mean

- Core requires serial FIFO and exclusion across two suspend/resume levels,
  global target submission, concurrent overlap, exclusion on both sides of
  an asynchronous barrier, group async, enter/leave, notify, NOW timeout and
  FOREVER waits, semaphore exhaustion and signal, once publication under
  contention and exactly one synchronous apply visit per index.
- Workers held in earlier callbacks cannot finish until every other requested
  worker drains. Removing the running-reader guard in a temporary queue.c
  lets the writer observe unfinished readers. Only that specific assertion
  counts as a catch. A crash, hang or different failure fails the check.
- Clock constructs a 1 ms deadline. Timeout independently passes a finite
  nonzero timestamp (1) to an entered group's wait. Target submits siblings
  to a suspended serial parent and checks exclusion after resume. R02 traps
  before these checks complete. Revisit the pin when R02 adds support.

## Boundary and provenance

Original Apache-2.0 host tests based on public dispatch interface semantics
([Dispatch documentation](https://developer.apple.com/documentation/dispatch))
and the pinned R02 public header and README. No SDK or external source vendored.
The Linux adapter replaces workqueue requests with detached pthreads, TSD with
thread-local slots, ulocks with a condition variable and broadcast, and traps
with diagnostic exits. Host libc and BlocksRuntime provide allocation and block
lifetime. R02 supplies the mutex code, queues and synchronization primitives.
No assertion about guest scheduling, QoS, Darwin ABI or kernel wake selection.
