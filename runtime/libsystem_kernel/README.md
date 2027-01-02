# runtime/libsystem_kernel: generated syscall and Mach layer (L04)

An original arm64 Mach-O dylib, `/usr/lib/system/libsystem_kernel.dylib`, generated from
recorded facts. It has every BSD syscall stub, every Mach trap stub, `mach_msg`, the MIG
client routines for task, thread, vm and host, and the `cerror` path. No source is
copied: `tools/record.py` reads a public XNU tag once and writes facts, and
`tools/gen.py` turns only those facts into assembly and C.

```sh
runtime/libsystem_kernel/check.sh                 # everything; exit 0 = pass
python3 -I tools/run.py --out build               # generate, build, inspect, round-trip, guest run
python3 -I tools/mutants.py --out build/mutants   # 10 planted bugs, each must fail
python3 -I tools/run.py --out build --write-vectors   # re-pin (review the diff)
python3 -I tools/record.py --xnu DIR --check      # re-record facts from an XNU checkout, compare
```

Needs python3, clang, ld64.lld, ld.lld, llvm-objdump and llvm-nm (LLVM 21.1.8 and 19.1.7
tested) and qemu-system-aarch64. Build output goes to `build/` and is never committed;
`vectors/v0.json` pins the table, the guest transcript and, for LLVM 21.1.8, the
library's sha256.

## What is generated

| Part | Count | Shape |
|---|---|---|
| BSD stubs | 446 (444 real, 2 unsupported) | `movz x16,#n; svc #0x80; b.hs cerror; ret` |
| Mach trap stubs | 63 | `movn x16,#(n-1); svc #0x80; ret` (x0 is the `kern_return_t`) |
| MIG routines | 166 of 210 | C, `mach_msg` with a per-thread reply port |
| Process queries | 3 | libproc wrappers around selector 336 in `src/proc.c` |
| Support | `mach_msg`, `mach_msg_overwrite`, `cerror`, `cerror_nocancel`, `___error` | C and `src/errno.S` |

805 exports in total. `facts/xnu-l04.json` holds 558 syscalls.master rows, 130 Mach trap
table slots, 61 user trap prototypes, 210 MIG routines and 31 constants, recorded from
xnu-12377.121.6 (commit ac9718fb, pinned in `PROVENANCE.json`).

**Process queries** use the generated `__proc_info` entry and existing errno path.
`proc_listallpids` converts bytes to a PID count, including a NULL-buffer
estimate. `proc_pidinfo` preserves byte counts and the 64-bit argument.
`proc_pidpath` limits buffers to 1024–4096 bytes and scans only within the
supplied capacity on success. All three return zero on syscall error.
The two-slide harness checks registers, scripted results and error cases
with prefilled buffers. It does not enumerate live processes or test the
startup kernel's routing of selector 336.

**Memory entry ownership.** `mach_memory_entry_ownership` (memory_entry 4900 + 2 = 4902)
is the only routine recorded from `memory_entry.defs`; the index still counts the whole
subsystem. The request is 56 bytes: complex header (remote COPY_SEND entry, local
MAKE_SEND_ONCE reply), one COPY_SEND port descriptor for the owner task at +28, NDR at
+40, then `ledger_tag` and `ledger_flags` at +48 and +52. The reply is the simple 36-byte
RetCode form, id 5002. The guest checks the request bytes, a null owner with
sign-bit arguments, a RetCode, and the reply id, server-died, size and complex-bit
refusals on both slides. It does not check a kernel server.

**Naming** follows the rules of Libsyscall's `create-syscalls.pl`, recorded as facts and
not copied: `NO_SYSCALL_STUB` rows, `__` prefixes, `$NOCANCEL` variants and
alias takeover. The literal result includes oddities such as `_____sigwait_nocancel`, which
matches the perl. Tirol also exports the public `_gethostuuid` at the existing
`___gethostuuid` stub for CoreFoundation. Both pointers (UUID buffer and timeout)
pass through to BSD selector 142. C05 returns ENOSYS until the guest has an
identity provider. The stub neither supplies a UUID nor reads the host identity.

**Errno.** A02 records the stub as `... b.cc ok; bl cerror`. The generated stub branches on
`b.hs` to a local trampoline, `b _cerror`, because Mach-O has no relocation for an
external conditional branch. It behaves the same: on carry set, `cerror` stores the low 32
bits of x0 in the thread's errno and returns -1. On carry clear, x0 is returned unchanged.
Mach traps never look at the carry flag.

**Per-thread errno** follows Darwin's TSD layout (docs/decisions.md, 2027-01-01 TSD row;
L04-1). `TPIDRRO_EL0` points at the thread's TSD, an array of 64-bit words. Slot 1 holds an
`int *` to the thread's errno, set by libpthread (L06). `___error` returns that pointer and
`cerror` stores through it; neither ever writes slot 1. If `TPIDRRO_EL0` is 0, or slot 1 is
still NULL (a launch TSD seeded before libpthread runs), errno is a static word in this image.

**Message vouchers.** CoreFoundation’s run loop reverts the previous state
and adopts the next received message. The version 1 table registered by
`__libkernel_voucher_init` supplies set, adopt and revert callbacks at LP64
offsets 8, 24 and 32. Registration publishes a process-lifetime table.
For builds combining these sources with the earlier L04-2 public wrappers,
omit the older registration and set definitions in f8240ddc
`src/public.h` lines 170–180. The shared implementation owns both symbols.

Without a registered handler, F04 supplies no live voucher rights.
With zero voucher disposition, `voucher_mach_msg_adopt` preserves the legacy
word at byte 16. For a null MOVE_SEND or COPY_SEND it removes the disposition
and raised-importance flag. Both cases return the LP64 all-ones unchanged
state, the only state accepted by the fallback `voucher_mach_msg_revert`. Live rights,
invalid dispositions and other restore tokens stop at `brk #0x4c06`.
The guest runs these three refusals separately on both slides. This does
not implement voucher objects or extend the kernel receive options.

**MIG reply port** (Tirol-defined, as in C04): the 32-bit name at TSD offset 16 (slot 2), or a
static word when `TPIDRRO_EL0` is 0. After an RPC, `mig_put_reply_port` leaves
the cached receive right intact. The explicit deallocation path handles
receive errors.

The two-argument arm64 `___gettimeofday` entry clears x2 before syscall
116, so only the timeval and timezone pointers reach the kernel. The raw
syscall also accepts an optional third output for absolute ticks. The C05 kernel writes guest memory and returns zero on success. The
normal carry branch reports errors through `_cerror_nocancel`.

The arm64 `___sigreturn` stub forwards all three arguments to syscall 184
and reports errors through `_cerror`. Signal context restoration depends
on the guest kernel.

The arm64 `___fork` wrapper checks carry before reading the child flag
in x1. It passes the child PID to the parent and returns zero in the child.
Errors use `_cerror`. L04 has no PID cache. The scripted guest checks both
return paths and errno without creating a process.

The arm64 pipe wrapper saves the output pointer in x9 across syscall 42.
On success it stores the read and write descriptors as two adjacent
32-bit integers and returns zero. On carry it uses _cerror without
touching the array. The caller must supply a writable pair.

**Unsupported entry points trap.** BSD rows that need custom assembly (vfork,
ptrace) become `movz x16,#n; brk #0x4c04`. MIG routines whose
types the generator does not handle (other out-of-line data, port arrays, variable-size inline
data) become `movz x16,#id; brk #0x4c05`. The kernel reports these as T0 UNSUPPORTED.

## Tests

`tools/run.py` runs 24 checks:

- **Inspect.** An arm64 dylib with the right install name, no dependencies, no undefined
  symbols, no rebases or binds, and exports exactly equal to `table.json`.
- **Round trip.** Every stub is disassembled and decoded back to its number and shape.
  The result must equal the table, and the table must cover the facts. Ten numbers are
  compared with A02's `spec/arm64/facts.json`. MIG ids must be the subsystem base plus the
  routine index.
- **E04.** E04 is not on main yet. `facts/e04-standin.json` (63 symbols from the A02 and
  C02 syscall lists) stands in, and every symbol must be exported.
- **Guest run.** The library is linked into a QEMU virt image with an EL1 fake kernel
  (`harness/kernel.c`) and an EL0 driver (`harness/driver.c`), at two slides. The run
  covers:
  - an errno vector: 8 stubs × 7 raw results, including C=1 with errno 0x7fffffff, and
    C=0 with -1, -4095 and values above 32 bits;
  - errno through TSD slot 1 (L04-1): two stub threads (`tests/l06_tsd_stub.h`) switched by
    `TPIDRRO_EL0`, 8 stubs × 5 raw results each. `__error()` must be the slot 1 pointer,
    errno lands in that thread's own word, slot 1 still holds the pointer afterwards, and the
    other thread's errno and the static word do not move. A launch TSD with slot 1 NULL and
    `TPIDRRO_EL0` = 0 both use the static word;
  - a sweep of all 446 BSD stubs and all 63 Mach stubs;
  - byte-exact MIG requests and replies for port destruction and membership, `task_info`, `host_info`, `_host_page_size` and
    `mach_vm_allocate`, with every `mach_msg` error path: reply mismatch, bad size, server
    died, overflow, send and receive errors, interrupted retries, and reply-port
    deallocation;
  - a sweep of all 165 MIG routines, checking the id, option, and send and receive sizes.

  The transcript must match `vectors/v0.txt` exactly at both slides.

Negative controls (`tools/mutants.py`):

| Mutant | Caught by |
|---|---|
| `pipe_order` | swapped read and write descriptors |
| `fork_child` | instruction check and nonzero raw PID in the child |
| `clock_x2` | instruction check and nonzero x2 sentinel in the BSD sweep |
| `no_carry` (stubs ignore C) | shape round trip and the errno vector |
| `carry_inverted` | errno vector |
| `wrong_nr` | round trip and the errno vector |
| `mach_sign` | Mach shape round trip and the Mach sweep |
| `mig_id` | byte-exact `task_info` |
| `mig_reply_id` | `host_info` reply-mismatch test |
| `errno_in_slot` (`src/errno.S` built with `-DL04_MUTANT_ERRNO_IN_SLOT`: errno stored into slot 1, the pre-L04-1 layout) | `errno_tsd_error_is_slot1_pointer`, `errno_tsd_slot1_word_kept` |

## Limits

- **Not verified against a Mac.** The MIG wire format, the message sizes and the
  `msgh_size` choice all come from source. Real MIG leaves `msgh_size` to the kernel, but
  this library writes it because Tirol's kernel checks it. Comparing these with macOS
  is blocked until I03 (no Mac available).
- `mach_vm_allocate` and the other routines with a trap fast path in Libsyscall are plain
  MIG here.
- **Harness ABI.** Seven MIG routines take more than 8 arguments (`vm_map`,
  `mach_vm_map`, `vm_map_64` and the `*remap*` routines). The ELF driver passes stack
  arguments in AAPCS 8-byte slots, not Darwin's packed layout. The sweep passes only
  zeros, so no byte-exact test depends on this.
- **L06 stub.** L06 (#211) is not on main, so `tests/l06_tsd_stub.h` models its thread:
  slot 0 self, slot 1 `&err_no` in the thread structure. The threads are TSDs switched by
  the fake kernel, not threads made by `pthread_create`. Replace with L06's header once it lands.
- The selected `mach_port` routines are `mach_port_destroy`, `mach_port_insert_member`,
  `mach_port_space_info`, `mach_port_extract_member`, `mach_port_set_attributes` and `mach_port_get_set_status`.
  The last routine accepts a single LP64 out-of-line descriptor for names
  and checks the byte size against the count before publishing either result.
  Space info uses a header-only request and validates both table and tree
  descriptors and counts before writing any of the five outputs.
  There is no `mach_task_self_` startup initialisation or
  Libc wrappers (see the PR's Stubs).
- The harness reuses C04's `runtime/libsystem/harness/boot.S` by path, and keeps its own
  `link.ld` because it needs the MMU on: Normal memory, read-only code, and no PXN on EL0
  text.
- `facts/xnu-l04.json` writes one underscore in the MIG routine name
  `task_register_dyld_shared_cache\u005fimage_info` as a JSON escape. A11's marker scan
  forbids the shared-cache file prefix (that word plus an underscore), and this name
  happens to contain it. The parsed name is exact.
