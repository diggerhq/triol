# tirol-machvm (K02)

The Mach VM interface for Tirol: `mach_vm_allocate`, `deallocate`, `protect`, `map` (anonymous
or from a memory entry), `region` (basic and extended info), `read`, `write`/`copy` (byte copies
between maps), `purgable_control`, `mach_make_memory_entry_64`, and the arm64 user fault that
resolves lazy zero-fill and copy-on-write or raises `EXC_BAD_ACCESS`. `no_std`,
`forbid(unsafe_code)`, no allocation, no external crates.

Built on A06 (`kernel/memory`) for frames, B01 (`kernel/mmu`) for every page-table change
(TLB maintenance and kernel aliases included), and F04 (`kernel/mach`) for task ports: the
kernelrpc traps (`trap::kernelrpc`, x16 = -10, -11, -12, -14, -15) act only when the target name
is the caller's own task port, otherwise `MACH_SEND_INVALID_DEST`, as the reference does.

```sh
kernel/machvm/check.sh   # fmt, clippy -D warnings, host tests, vector, mutants, aarch64 build
```

## Named entry ports

Use one serialized `Vm` and `Ipc` pair for the lifetime of the kernel.
After `make_memory_entry`, call `publish_entry(ipc, task, entry)` once.
On failure the caller still owns the entry and can retry or call
`entry_release`. On success IPC owns its lifetime. Only the returned
task-local send name may cross the user boundary. Resolve a name in the
caller's space with `entry_for_port` immediately before using it. Never
keep the resulting slot ID across an IPC change or task teardown.

Wrap IPC operations that can release rights with
`vm.ipc_update(env, ipc, |ipc| ...)`. It calls `reap_entry_ports` even
when a receive returns an error or the closure destroys a task. Direct
IPC users must still reap explicitly after operations that can drop rights.
This scans at most 16 entries after IPC commits or rolls back. A message
in flight holds a send right. At zero senders the scan releases the port
and the named reference exactly once. Existing mappings survive. Skipping
the scan leaves those resources reserved.

## Current-task memory accounting

The verified allocation trap records a kernel-only task lifetime on fresh
purgeable objects. Task slots can be recycled. Lifetime numbers are local
to the IPC instance, grant no rights and never wrap. A caller with a send
right to the whole entry and its own task control port or live identity
token can call
`vm.claim_entry(ipc, caller, name, owner, tag, 0)`. Only the original
allocator can claim or retag the object. Default, media, graphics and
neural tags are supported. Network, nonzero flags, partial entries,
untracked objects, foreign targets and ownership transfers are rejected.

`vm.ledger(ipc, task, tag)` counts tagged objects and resident bytes split
by volatility from the live object and page tables. At most 48 object and
128 resident slots are scanned. A second name or mapping adds no charge.
Lazy faults add bytes, purge removes bytes and the final release removes
the object. A surviving foreign reference keeps the original lifetime on
the object after exit. No live task inherits that balance. These figures
exclude untagged objects and provide no compressed or physical footprint
statistics.

The interface checks follow the pinned XNU vm_memory_entry.c and
vm_statistics.h listed in PROVENANCE.json. The supported scope above is
a local restriction. The opt-in C05 entry-owner profile accepts MIG 4902.
The identity token carries the IPC task lifetime, confers no control
and cannot resolve to a new task occupying the same slot.
WebCore's `VM_PROT_IS_MASK`, `MAP_MEM_USE_DATA_ADDR` and
`VM_FLAGS_RETURN_DATA_ADDR` still require separate VM support.

## Tests

- `cargo test --locked --manifest-path kernel/machvm/Cargo.toml --test ports`
  covers type and namespace checks, stale names, duplicate publication,
  table exhaustion, message transfer and rollback, receiver teardown,
  protection checks and recovery of the final frame. The accounting cases
  contrast a failed copyout that keeps a queued message with a short receive
  that destroys it. They also check slot reuse, retagging and purge.
- In `kernel/machvm/check.sh --qemu` the kernel transfers a named entry
  between tasks and releases both send rights before EL0 reads and writes
  the shared frame. A task port fails entry lookup and an entry port fails
  task lookup. The kernel checks one graphics page for the two mappings,
  rejects the peer claim and verifies a zero balance after both maps exit.
  The original guest transcript and teardown counts still apply.


- Positive: two tasks map one memory entry and see each other's writes
  (`tests/vm.rs::positive_two_tasks_share_…`, pinned in `vectors/v0.json`).
- Negative control: an EL0 store through a read-only mapping gives
  `EXC_BAD_ACCESS`, code 2 (`KERN_PROTECTION_FAILURE`), subcode = fault address; an unmapped
  address gives code 1 (`KERN_INVALID_ADDRESS`).
- `vm_region` reports the `VM_MEMORY_MALLOC_*` user tag, share mode and protections.
- COW through `mach_vm_read` and copy entries, purgeable states, clipping, teardown returning
  every frame and table, and the kernel alias restored after an executable page is freed.
- Map entry bound (L02-3-1): `MAX_ENTRIES` = 256 entries in one pool shared by every map of a
  `Vm`, so a single map can hold all 256 (dyld leaves three per image: about 80 images).
  `tests/entries.rs`: 40 dyld-shaped images plus dyld, store, handoff and stack (126 entries) map
  into one map with the expected layout; past the bound `vm_allocate`, `vm_map` (anonymous or from
  a memory entry), an overwrite and a clipping `vm_protect` give `KERN_RESOURCE_SHORTAGE` and leave
  the map, and the other map sharing the pool, unchanged. The pool (not one table per map) keeps
  `Vm` at about 17 KiB, which a 128 KiB debug kernel stack can still build by value; 4 maps × 256
  per-map entries (54 KiB) overflowed it in `qemu/`. Entries are not coalesced (K02 never did).
- `mutants.py` plants 17 bugs; each must fail a test.
- `./check.sh --qemu` boots `qemu/` (debug build, QEMU virt, TCG) and runs real EL0 code:
  two tasks, a `mach_vm_allocate` kernelrpc trap, a shared memory entry read and written
  from both tasks, `vm_region`, a COW break, then the negative controls (store to read-only
  → code 2, load from unmapped → code 1, allocate on a foreign task → `MACH_SEND_INVALID_DEST`)
  and teardown to zero frames. The transcript must equal `qemu/expect/pass.txt`, and the same
  run must fail against a copy with the wrong bad-access code. Boot code is adapted from B06.

## Facts and assumptions

Values come from xnu-12377.121.6 sources (hashes in `PROVENANCE.json`), not from a Mac:

- The EXC_BAD_ACCESS code is the `vm_fault` return: 2 for a write to read-only, 1 for unmapped.
- `VM_REGION_BASIC_INFO_COUNT_64` and `VM_REGION_EXTENDED_INFO_COUNT` are both 9 (36 bytes).
- Assumed: a fixed address outside the window gives `KERN_INVALID_ADDRESS`, and a fixed overlap
  without `VM_FLAGS_OVERWRITE` gives `KERN_NO_SPACE`.

## Unsupported (reported as `Fail::Unsupported`, never faked)

W+X protections (`vm_prot_wx`), `VM_PROT_COPY`, superpage/4GB-chunk/random-address/permanent
flags, unaligned entry offsets, ranges spanning entries for `read`, a bad user pointer in a
kernelrpc trap (`kernelrpc_bad_user_pointer`), and touching a purged page (`vm_purged_touch`).

## Hooks needed from other tickets

- F04: MIG dispatch on the task port for `mach_vm_region/read/write/copy/map` with an entry and
  `mach_make_memory_entry_64`; today those are kernel-side calls.
- F02: `mmap` and these calls need one map per task; F02's `Vm` should route through this crate.
