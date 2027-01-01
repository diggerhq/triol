# tirol-bsd (B02)

The first three Darwin BSD calls: `exit` (1), `write` (4) and `getpid` (20), behind a typed
trap decoder. `no_std`, `forbid(unsafe_code)`, no allocation, one path dependency
(`../memory`, A06).

```sh
kernel/bsd/check.sh          # fmt, clippy -D warnings, host tests, aarch64-unknown-none-softfloat build, T0 grammar
python3 kernel/bsd/mutants.py  # 20 planted bugs, each must fail the tests
```

Toolchain: the repository's `rust-toolchain.toml` (1.90.0) plus `clippy`.

## Blocking kevents (B02-1)

Kernels with a K04 engine link the standalone `kevent/` adapter and call
`tirol_bsd_kevent::handle_svc` with the running task, ESR, frame, K04-1 context
and write handler. Bind `calls::write` to A06 and the output sink as in
`kevent/tests/traps.rs`. K04-1 imports B02 for the frame and decoder, so the
adapter depends on both crates to avoid a Cargo cycle.

Both entry points share `calls::dispatch_with`. After checking task state it
offers only exact BSD 369 (kevent64), 374 (kevent_qos) and 375 (kevent_id)
to K04-1. Keep the decoder's `Unsupported::Bsd` classification for K04-1's
claim check. A declined call follows the original ENOSYS path. The v0
`handle_svc` and `dispatch` lack an engine and use `Outcome<Infallible>`,
so their existing exhaustive matches and unsupported results still work.

On `Outcome::Block(p)`, save the unchanged frame and token, park on `p.id()`
and call `tirol_bsd_kevent::resume` with the same task, frame and engine,
current time and current user memory on wake. K04 re-collects events and
copies out the event list again without replaying changes. Replace the token
and park again if necessary. Return to EL0 only on Resume.

### Reproduce

```sh
# In a shallow checkout fetch the two pins first.
git fetch origin 14d7bd104273da0bfe53b419dee03b9b90ccf46e 36fa49711edbd1dc91e8fe09f7b5cda70a70c606
kernel/bsd/check.sh --qemu
```

`kevent/check.py` extracts only K04 and K04-1 from these commits into a
temporary tree alongside the current local dependencies. It patches a copy
of K04-1's guest entry to use B02 dispatch, exit and resume. The original
EL0 programs, scheduler, runner and K04 expected transcript stay unchanged.
This MMU-off test retains K04-1's guest memory checks, local pipe and kqueue
descriptors, Mach IPC adapter and thread/workqueue helper traps.

The adapter tests replay `vectors/kevent-v0.txt` (negative nevents distinguishes
EINVAL from ENOSYS) and force a spurious wake before a real EVFILT_USER wake.
Five TCG runs and one with -icount must match K04's K04Q and T0 lines exactly
(excluding timing stats). Negative runs use -icount to isolate the 10 ms
dispatch_after deadline from host scheduling. The checker requires the exact
case failures and a terminal K04Q FAIL. Returning zero on Block fails
mach_source at exit 11 and user at exit 80 before the watchdog. A lost
Mach wake produces FAIL timeout. The wrong 374 decoder and stale resume
controls also have distinct expected failures.

## Layers

| Module | Does | Knows nothing about |
|---|---|---|
| `frame` | A07 v0 frame: 34 u64 (x0..x30, sp_el0, elr_el1, spsr_el1); ESR/FAR as separate `Diagnostics`; `set_ok` / `set_err` | calls |
| `decode` | `decode(esr, &frame) -> Trap`: `Svc(Request)` or `Other { ec }` | tasks, memory, output |
| `task` | `Task`: positive `Pid`, `RunState`, 3-entry descriptor table (0 read-only, 1 stdout, 2 stderr) | registers |
| `calls` | `handle_svc` / `dispatch` -> `Outcome` (`Resume`, `Block`, `Exit`, `Unsupported`, `KernelPanic`) | serial format |
| `serial` | `T0` output: `DATA` records (hex only here, split at 512 bytes), `EXIT`, `UNSUPPORTED` | calls |

## Register convention (raw kernel, not libc)

- Success: PSTATE.C (SPSR bit 29) cleared, even if stale; x0 = result; x1 = 0.
- Failure: C set; x0 = positive Darwin errno (EBADF 9, EFAULT 14, EINVAL 22, ENOSYS 78); x1 = 0. Never -1.
- All other registers, SP, ELR (already past the SVC) and the other SPSR bits are untouched.
- `int` arguments (fd, exit status) are the low 32 bits of their register, as in XNU's argument structs.

## write

Order follows XNU `write_internal` (`bsd/kern/sys_generic.c`, read at the A02 pin):
`nbyte > INT_MAX` → EINVAL; fd not open for writing → EBADF; `nbyte == 0` → 0 with no
memory access and no output record; any byte of `[buf, buf+nbyte)` unreadable (unmapped,
guard, no read permission, or the range wraps) → EFAULT with **nothing** written; the
stream's sink budget too small → `Unsupported(OutputLimit)` (never truncated). Otherwise
the bytes are copied through A06 `copy_in` in 256-byte chunks to that stream's sink only.

## Decisions on A02's two open facts (for the coordinator to record)

- `syn.unknown_call`: **ENOSYS return, no SIGSYS.** Every unserved request (unknown BSD
  number, indirect x16=0, Mach trap, machdep, `svc #imm` ≠ 0x80) gives
  `Outcome::Unsupported(reason)` with C=1, x0=78, x1=0, so resuming can never read as
  success; the caller emits `T0 UNSUPPORTED <launch> <what>` and resumes. v0 has no
  signals, and contracts v0 requires the record even when the guest handles the error.
  macOS instead posts SIGSYS (default: death) for `nosys` numbers; that divergence is deliberate.
- `syn.nr_width`: **strict 64-bit selector.** v0 x16 must equal 1, 4 or 20 exactly;
  0x10004 is `bsd_65540`, not write (macOS truncates to 16 bits). A sign-extended
  negative 32-bit x16 is a Mach trap (`mach_<n>`); 0x80000000 is `machdep`.

`what` names: `bsd_<decimal x16>` (contract), `mach_<n>`, `machdep`, `svc_<decimal imm>`, `write_limit`.

## Tests

- `tests/calls.rs` (16): stable positive PID across stale carry; exact bytes (challenge
  with control bytes, 1000 bytes across a page boundary and chunks); stdout/stderr
  separation; EBADF (0, 3, 99, -1, INT_MAX, INT_MIN, and before the buffer check); EFAULT
  (unmapped, null, guard, no-read, readable head with unmapped tail, window top, u64::MAX);
  zero bytes (valid, null, unmapped pointers; bad fd still EBADF); no overflow (wrapping
  range, u64::MAX and 2^31 lengths, INT_MAX); sink budget; carry vs errno; nine unsupported
  shapes; non-SVC exception; decoder alone; exit codes 37, 0, 293→37, -1→255, closed fds,
  no calls after exit, exact kevent selectors with and without a router.
- `tests/abi.rs` (3): reads `spec/arm64/facts.json` and `vectors.json` with a test-only
  JSON reader; constants must equal the settled facts; all 10 vectors meet their
  `tirol-v0` expectation; frame size/offsets match the A07 contract.
- `tests/vector.rs` (3): replays two launches through the calls and the `T0` sink and
  compares `vectors/v0.json` (registers) and `vectors/v0.txt` (serial) byte for byte
  (`TIROL_WRITE_VECTOR=1` rewrites; review the diff). `check.sh` validates every
  `v0.txt` line against the A08 runner's `GRAMMAR` and `data_bytes` limit.
- `mutants.py`: 20 planted bugs including missing 374 and wrongly claiming 370.

## Limits

- The original v0 checks are host-level only. For the full system, the integrated T0 run needs B01 (MMU), B05 (task) and
  A07's entry path. The frame type is a local copy of the A07 contract shape until the
  coordinator publishes shared types.
- `errno.write_efault` stays unverified against a Mac (no reference machine). Tirol fails
  the whole write on EFAULT; macOS may write a prefix for some file types.
- The pre-check probes pages, then copies; this relies on no concurrent unmap (one vCPU,
  `&AddressSpace` held for the call). SMP would need the space locked across the write.
- No stdin, no other descriptors, no indirect syscall.

## Provenance

Original code written for this ticket by Claude (OpenComputer thread), Apache-2.0 per
docs/decisions.md; `kernel/**` is covered by the repository provenance record. Facts from
`spec/arm64` (A02) and the Arm Architecture Reference Manual (ESR_EL1.EC 0x15, ISS imm16,
SPSR C bit). XNU `bsd/kern/sys_generic.c` at `9b6e7590204b89788e28b137ddfc897bb1292d8b`
(APSL-2.0) was read for the write argument order only (A11 decision 2); no code or text copied.


B02-1 additions are original Apache-2.0 work by Codex, based on the in-tree
B02 and pinned Tirol K04/K04-1 interfaces and fixtures. The guest patch
adapts the K04-1 harness under the same license.

## Signal termination (L03-1-1)

Claim against [L03-1-1](https://github.com/diggerhq/triol/blob/f7c8be0d/first-wave/next/L03-1-1.md)
on B02-1 197ce51b. The standalone `abort/` adapter links B02 with
L03-1 08a1ebdb, which already imports B02. Only `kernel/bsd/` is owned here.

Call `tirol_bsd_abort::handle_svc` with the task, original ESR and frame,
launch and memory context, live-PID lookup, infallible diagnostic writer,
and descriptor output. B02 checks task state before offering 521
(abort_with_payload) or 520 (terminate_with_payload) to L03-1. That pin
has no separate abort_with_reason selector. L03-1 alone checks user bytes
and emits diagnostics. The adapter maps Resume directly and maps signal
death to B02's `Terminate { signal, diagnostic }` with optional namespace,
code and flags. The escaped reason stays in the writer. The supervisor
must consume the task on Terminate without resuming, recording an exit
code, or repeating SIGNAL. B02's Task does not reap itself on this path.

`calls::dispatch_extended` takes separate kevent and payload hooks.
The diagnostic type defaults to Infallible, so existing v0 and kevent-only
callers cannot receive Terminate. The payload-only adapter declines kevents.
The decoder stays unchanged because both handlers use it to claim calls.

Run `kernel/bsd/abort/check.sh` with the L03-1 commit available locally
(see the pin in the script). It extracts the unmodified handler into a
temporary tree, checks the adapter, rejects two mutations there and runs
L03-1's full check. The adapter test is hosted. The guest runs prove
compatibility with the two predecessor suites, not supervisor integration.
Original Apache-2.0 code using the pinned L03-1 interface.
