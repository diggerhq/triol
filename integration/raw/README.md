# integration/raw: B06, the first kernel demonstration

One QEMU `virt` boot of a real Tirol kernel that runs three arm64 Mach-O tasks at EL0 and
prints contract v0 T0 records. It is the G1 demonstration. The kernel links the real crates,
unchanged, as path dependencies:

| Crate | Ticket | Used for |
|---|---|---|
| `kernel/boot` | A01 | DTB facts, `BootInfo`, the reserved challenge page at `INPUT_BASE` (0x41000000) |
| `kernel/mmu` | B01 | the 16 KiB kernel map (TTBR1), per-task TTBR0 spaces, ASIDs |
| `kernel/memory` | A06 | `AddressSpace`, `FrameAllocator` (user frames and table frames), guard probes |
| `kernel/traps` | A07 | vectors, `run_user`, classified SVCs and faults |
| `kernel/image` | A05 | Mach-O parsing into a `SegmentPlan` |
| `kernel/bsd` | B02 | syscall semantics (`exit`, `write`, `getpid`), T0 serial records |
| `kernel/tasks` | B05 | launch (segments, stack, guard, challenge page, entry frame) and task exit |

`kernel/src/guest.rs` is glue only: boot with the MMU off, switch to the final kernel map,
read the challenge, build the allocators, install the supervisor callbacks, then launch.

## What one boot does

```
T0 BOOT 14
T0 START 1   success (A04), pid 1, asid 1   -> T0 DATA 1 1 <challenge>, T0 EXIT 1 37
T0 START 2   guard_fault (A04), pid 2        -> T0 FAULT 2 GUARD
T0 START 3   success (A04), pid 3, asid 3   -> T0 DATA 3 1 <challenge>, T0 EXIT 3 37
T0 CLEAN 0 0                                 frames and descriptors back to the pre-launch baseline
T0 END                                       then PSCI SYSTEM_OFF
```

The challenge is 16 fresh bytes the host runner (`qa/runner/t0.py`) loads at 0x41000000 for
each run; the same ELF passes with different challenges (no relink). The `probes` build
instead creates two `probe` tasks (pid 1 and 2, asid 1 and 2) that are both live before
either runs, then runs `success` as task 3. `payloads/probe.s` (original) checks:

- `getpid` returns its own pid, written back as 4 LE bytes (`T0 DATA n 1 0n000000`);
- `write` to an unmapped buffer (0x10), to the stack guard page, and to a buffer whose head
  is mapped and tail unmapped each return EFAULT (14) with carry set; a zero-length write returns 0;
- an unknown call (x16 = 999) returns ENOSYS (78) with carry, and the kernel prints
  `T0 UNSUPPORTED n bsd_999`;
- it then exits 37. Any wrong result exits with its own status in 100..116.

## Check

```
integration/raw/check.sh
```

Needs rustup 1.90.0 with `aarch64-unknown-none-softfloat`, python3, qemu-system-aarch64
(`virt-8.2`) and LLVM (`llvm-mc`, `llvm-objcopy`, `llvm-readobj`); the CI image has all of
them. Takes about 10 s. Steps:

1. `cargo fmt --check`.
2. Payloads: A04's `fixtures/static/build.sh` (unchanged, `ASM=llvm`) plus `probe.s`; all
   three sha256 must match `vectors/b06-v0.json`.
3. Nine kernel builds (the scenarios and controls below), debug profile as in B03.
4. T0 runner, positive: G1 twice (one ELF, two challenges) and `probes` against
   `expect/probes.json`.
5. Diag: builds with `diag` print `TIROL DIAG` lines (ESR/FAR/ELR of each trap, pid/asid,
   live user and table frames per launch and after each exit). `tools/diag.py` runs them
   under the same QEMU profile and checks that evidence independently: the fault is an EL0
   data abort (EC 0x24, translation) with FAR inside the guard page below SP; every task
   closes its descriptors and frees its frames; the two probe tasks are live at once with
   twice the frames.
6. Negative controls, each must be rejected for its own reason:

| Build | Weakens | Rejected as |
|---|---|---|
| `neg-leak` | skips task exit for the faulting task | `cleanup_delta` (`T0 CLEAN 8 3`) |
| `neg-zero-challenge` | hands tasks zeros, not the host challenge | `wrong_challenge` |
| `neg-resume-fault` | skips the faulting instruction and resumes | `wrong_status` (`T0 EXIT 2 80`) |
| `probes neg-same-pid` | gives both live probe tasks pid 1 | `wrong_challenge` on task 2's DATA |
| `diag` | untyped output after BOOT | `untyped_output` (T0 runner) |
| `diag neg-leak` | as `neg-leak` | `tools/diag.py`: launch 2 never ended |

No payload runs on the host: payloads are only assembled, packed and embedded as data in
the kernel ELF, and execute at EL0 inside QEMU.

## Evidence

From one `check.sh` run with QEMU 11.1.2 (TCG) on the OpenComputer worker:

- `evidence/g1-serial.txt`: the serial console of the passing G1 boot.
- `evidence/g1.cast`: the same run as an asciinema v2 cast (`asciinema play evidence/g1.cast`),
  timed from the runner's serial events. Both come from `evidence/g1-run.json` via
  `tools/evidence.py`, which checks them against the record's `serial_sha256`.
- `evidence/g1-run.json`, `g1-run-2.json`, `probes-run.json`: T0 runner records.
- `evidence/diag-g1.txt`, `diag-probes.txt`: diag transcripts.
- `evidence/check.log`: the full check output.

## Limits and follow-ups

- Two descriptor tables: B02's `Task` (3 fds) serves call semantics, while B05's `Handles`
  closes descriptors on exit and gives the CLEAN descriptor count. They agree today because
  both start with fds 0..2 and no call opens or closes one. Merging them is a proposed
  coordinator follow-up.
- A07's callbacks receive the SVC immediate, not ESR_EL1; the glue rebuilds the syndrome for
  B02 (`EC 0x15, IL, imm16`), which is exact for SVC.
- Single vCPU, interrupts masked, no scheduler: tasks run to a terminal outcome in order.
  Callback state lives in statics for that reason.
- Release builds of A07 fail to assemble (`.if tirol_el0_probe_end - tirol_el0_probe` is not
  absolute under opt-level 3); the debug profile is used, as in B03.
- QEMU only. No hardware run.
