# kernel/bsd-proc — K11-3

A `no_std` router from the BSD trap layer to the process layers. `Router::route(sys, esr, frame)`
decodes a Darwin `svc #0x80` from B02's `TrapFrame` and returns `Some(Outcome)` for the numbers it
owns, `None` for everything else (B02 keeps those), so B02's owner can chain it without this crate
editing `kernel/bsd`.

| Nr | Call | Goes to |
|---|---|---|
| 244 | posix_spawn | K11 `Spawner::spawn` over F06 (`tirol-spawn-f06`), then a new F03 thread |
| 59 | execve | K11 `Spawner::execve`, then `Loader::entry` replaces the frame |
| 7 | wait4 | F06 `wait4`; `Waited::Block` parks the F03 thread |
| 37 | kill | F06 `kill` |
| 42 | pipe | F06 `pipe` (x0 read fd, x1 write fd) |
| 1 | exit | F06 `exit` → `Outcome::Exit` |
| 82, 147 | setpgid, setsid | K11 |
| 336 | proc_info (1 listpids, 2 pidinfo) | K11 |
| 3, 4, 6 | read, write, close on F06 pipe/file fds | F06 (console fds return `None`, B02 keeps them) |
| 20, 39 | getpid, getppid | F06 (B02's single-task getpid is wrong once there are several) |

Contract for the caller: after any `Some(_)`, call `Router::next` (F03 `pick`, which also ends
threads of processes killed while switched out). A blocked call rewinds ELR by 4 and parks the
thread; `settle` (run after every routed call) unparks threads whose F06 block cleared, so the
`svc` re-executes after the wake. No spinning: a parked thread is not in F03's run queue.

Check: `tools/with-deps.sh [--qemu]` (F06 and K11 are unmerged; see `tests/STUBS.md`).

### EL0 evidence

Run `kernel/bsd-proc/tools/with-deps.sh --qemu` from the repository root with
Rust 1.90.0 (clippy, rustfmt, aarch64-unknown-none-softfloat), Python 3 and
qemu-system-aarch64 supporting virt-8.2. The wrapper stages both pinned trees
from local Git objects or fetches them from origin. A shallow private checkout
needs read access to those commits.

A07 returns the actual EL0 registers to the harness after each SVC. The harness
passes ESR_EL1 and the converted frame to the router and enters the thread F03
selects. The trusted integer-only programs share a 16 KiB RAM window at
0x44000000 with the MMU off. The child writes A08's fresh 16 bytes into the
inherited pipe. The parent checks the reaped PID and status, reads the pipe,
writes the result to stdout and checks both error paths in assembly.

This component uses a single T0 launch for the process tree. DATA fd 1 is
parent stdout, fd 2 is the harness's hex-encoded syscall and event trace.
The first wait4 retains its input registers on block. The judge requires
exactly one retry after the child exits, then ECHILD on a separate wait.
The dropped-wake build must reach F03 deadlock after child exit and time out
there. A08 records both runs under evidence/run.*. This is a synthetic
component test, with the limits in tests/STUBS.md. It does not exercise G1.
