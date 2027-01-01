# tirol-tasks (B05)

Task launcher: turns an A05 `SegmentPlan` into a new owned A06 address space and an A07 user frame for the v0 synthetic challenge convention. `no_std`, `forbid(unsafe_code)`, no external crates; path dependencies on `kernel/image`, `kernel/memory`, `kernel/traps` and `kernel/mmu` (B01). Address-space operations go through a `Backend`: `B01` drives B01's machine (real stage-1 tables, W^X kernel aliases, table release); `A06` drives a bare A06 space with caller-supplied adapters (recorded traces and host doubles in the tests).

```sh
kernel/tasks/check.sh              # fmt, clippy -D warnings, host tests, vector, A04 launch, aarch64-unknown-none-softfloat build
MUTATE=1 kernel/tasks/check.sh     # also the mutation sweep (25 planted bugs, each must fail a test)
```

`check.sh` builds the A04 payloads with `fixtures/static/build.sh` (ASM=llvm) when `llvm-mc` is on PATH, or uses `A04_DIR`; otherwise it prints `A04 launch NOT RUN`.

## API

- `launch::<P>(image, plan, cfg, challenge, pid, asid, backend) -> Result<Task<P>>`, with `backend` = `B01 { machine, frames, tables }` or `A06 { frames, mem, hw }`
- `check` / `check_segments`: the launcher's own plan checks, run before anything is allocated.
- `Task`: `pid`, `frame` (A07 `TrapFrame`), `space` (A06 `AddressSpace`), `handles`; `exit(backend) -> Exit` closes every descriptor in ascending order, then destroys the space.
- B05-1: `Task::space_mut` (the live task's A06 `AddressSpace`, for mappings after launch, e.g. a stack and guard per extra thread) and `Backend::unmap(space, va, len)` (no holes; invalidates, then returns every frame). Map with `Backend::map_zeroed` plus A06 `map_guard`; `exit` still destroys whatever is left.
- `Config::V0`: window `[0x4000, 2^47)`, stack top `0x7fff_ffff_0000` (stack page below it, guard page below that), challenge page `0x7fff_fff0_0000`, budget 64 pages.

## What a launch does

1. Checks, without trusting A05: 16 KiB granule; stack, guard and challenge pages aligned, inside the window and distinct; 1..=8 segments; each segment page-aligned, non-empty, non-wrapping, inside the window, not overlapping another segment or a reserved page; file bytes inside the image actually passed and no larger than memory size; permissions valid A06 pairs (no W+X, no W/X without R, initial within maximum); PC 4-aligned inside the initialized bytes of an initially executable segment; page budget and table capacity. PID positive.
2. Creates the address space (claims the ASID; B01 also allocates the root table).
3. Per segment: maps zeroed frames at R (none if the maximum lacks R) with the segment's maximum, copies the file bytes with `kernel_write`. Bytes past the file size stay zero (BSS).
4. Stack page RW, guard page (never backed), challenge page R with the 16 bytes at its start.
5. Protects each segment to its initial protection, so text becomes executable only after its bytes are in (A06 emits the instruction sync there).
6. Entry frame: PC from the plan, SP = stack top, x0 = challenge VA, x1 = 16, x2..x30 zero, SPSR = 0 (EL0t, DAIF and NZCV clear). The file's thread state is never read beyond the PC (A05 reads only the PC; `file_thread_state_is_ignored` feeds a hostile state: EL1h, masked DAIF, kernel SP, non-zero registers).

Any failure after step 2 destroys the space (every frame, every translation table and the ASID returned, after invalidation) and reports `Error::Memory { step, err }`; a failure of that rollback is `Error::Rollback` and fatal.

## Evidence

- `tests/launch.rs`: entry state; loaded bytes, zeroed BSS and stack, RX text, RW data, R challenge, guard at the A04 probe address; map-load-sync-protect order; rollback after every allocation (including after each segment: allocation 1, 3, 4 and 5), every zero-fill and every write, each followed by a clean relaunch with the same ASID; twelve rejected configurations with no allocation and no hardware action; 22 hostile plans A05 would refuse; close-on-exit order and frame release; fresh memory on relaunch; two live tasks with distinct frames and a refused live ASID.
- `tests/b01.rs`: launch and exit through the real B01 machine: every user descriptor in the walked tables matches the plan (text U_RX, data U_RW, read-only U_R, stack U_RW, challenge U_R, no descriptor at the guard or the A04 probe), RAM holds the file bytes with zeroed BSS, the text frame's kernel alias is read-only while executable and the W^X alias checker passes; exit invalidates the ASID, frees every frame and table and restores the alias. Rollback after every user-frame and every table allocation leaves no frame, table, root, executable-frame entry or sticky error, and the ASID relaunches.
- B05-1 (`tests/b01.rs`, `tests/launch.rs`): a second thread stack plus guard mapped through the real B01 tables (U_RW descriptor, zeroed, guard missing), unmapped (frame back to baseline, descriptor gone), mapped twice more and freed by `exit` (`clean`); maps over the first stack, its guard, the challenge and a segment, and unmaps over a hole, are refused with frame, table, slot and descriptor counts unchanged; through A06 the frame is released only after Unmap, InvalidateVa and Barrier.
- `tests/a04.rs`: the real A04 `success` / `guard_fault` / `success` bytes (digests `277a8e31…` and `55411797…`) launched in sequence; text equals the file, guard at `align_up(sp, 16 KiB) - 32 KiB`, frame counts back to baseline after each exit.
- `tests/vector.rs` + `vectors/v0.json`: launch input, entry frame, full launch and exit action traces (v=0, lower-case hex). Rewritten only with `TIROL_WRITE_VECTOR=1`.
- `mutants.py`: 25 planted bugs (B05-1: B01 unmap leaking one frame, A06 unmap doing nothing; B01 create failure leaking the space, B01 destroy leaving tables, mapping without tables, no rollback, checks skipped, wrong x0/x1/SP/SPSR, executable before load, no final protect, no guard, challenge missing or writable, file bytes not loaded, each plan check removed, close order, descriptors left open); all caught. Log: `evidence/check.log`.

## Limits

- Host model only. B01's real table code runs on the host with sparse RAM and a counting TLB/cache double; no guest run. EL0 entry with this frame on QEMU and the fault path are B03/B06 work.
- PC outside the Mach-O header and commands is A05's check; the launcher does not re-parse the file to repeat it.
- One stack page, one challenge page, fixed layout; no ASLR. Descriptors are a fixed 8-entry table with v0 stdin/stdout/stderr; B02's `tirol-bsd` has its own 3-entry table, to be reconciled by B06 or the coordinator.
- Dropping a `Task` without `exit` leaks its frames (visible in A06 `live_frames`).
