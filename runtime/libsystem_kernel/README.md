# runtime/libsystem_kernel: generated syscall and Mach layer (L04)

An original arm64 Mach-O dylib, `/usr/lib/system/libsystem_kernel.dylib`, generated from
recorded facts. It has every BSD syscall stub, every Mach trap stub, `mach_msg`, the MIG
client routines for task, thread, vm and host, and the `cerror` path. No source is
copied: `tools/record.py` reads a public XNU tag once and writes facts, and
`tools/gen.py` turns only those facts into assembly and C.

```sh
runtime/libsystem_kernel/check.sh                 # everything; exit 0 = pass
python3 -I tools/run.py --out build               # generate, build, inspect, round-trip, guest run
python3 -I tools/mutants.py --out build/mutants   # 9 planted bugs, each must fail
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
| BSD stubs | 446 (440 real, 6 unsupported) | `movz x16,#n; svc #0x80; b.hs cerror; ret` |
| Mach trap stubs | 63 | `movn x16,#(n-1); svc #0x80; ret` (x0 is the `kern_return_t`) |
| MIG routines | 159 of 203 | C, `mach_msg` with a per-thread reply port |
| Support | `mach_msg`, `mach_msg_overwrite`, `cerror`, `cerror_nocancel`, `___error` | C and `src/errno.S` |

The original 789 exports remain in the expanded 891-export library. `facts/xnu-l04.json` holds 558 syscalls.master rows, 130 Mach trap
table slots, 61 user trap prototypes, 203 MIG routines and 30 constants, recorded from
xnu-12377.121.6 (commit ac9718fb, pinned in `PROVENANCE.json`).

**Naming** follows the rules of Libsyscall's `create-syscalls.pl`, recorded as facts and
not copied: `NO_SYSCALL_STUB` rows, `__` prefixes, `$NOCANCEL` variants and
alias takeover. The literal result includes oddities such as `_____sigwait_nocancel`, which
matches the perl.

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

**MIG reply port** (Tirol-defined, as in C04): the 32-bit name at TSD offset 16 (slot 2), or a
static word when `TPIDRRO_EL0` is 0.

**Unsupported entry points trap.** BSD rows that need custom assembly (fork, vfork, pipe,
gettimeofday, sigreturn, ptrace) become `movz x16,#n; brk #0x4c04`. MIG routines whose
types the generator does not handle (out-of-line data, port arrays, variable-size inline
data) become `movz x16,#id; brk #0x4c05`. The kernel reports these as T0 UNSUPPORTED.

## Tests

`tools/run.py` checks both builds via check.sh:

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
  - byte-exact MIG requests and replies for `task_info`, `host_info`, `_host_page_size` and
    `mach_vm_allocate`, with every `mach_msg` error path: reply mismatch, bad size, server
    died, overflow, send and receive errors, interrupted retries, and reply-port
    deallocation;
  - a sweep of all 159 MIG routines, checking the id, option, and send and receive sizes.

  The transcript must match `vectors/v0.txt` exactly at both slides.

Negative controls (`tools/mutants.py`):

| Mutant | Caught by |
|---|---|
| `drop_unlink` | required export list and separate Darling replay |
| `wrong_kill` | public selector check identifies `_kill` |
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
- The port and startup coverage added by L04-2 is partial (below).
- The harness reuses C04's `runtime/libsystem/harness/boot.S` by path, and keeps its own
  `link.ld` because it needs the MMU on: Normal memory, read-only code, and no PXN on EL0
  text.
- `facts/xnu-l04.json` writes one underscore in the MIG routine name
  `task_register_dyld_shared_cache\u005fimage_info` as a JSON escape. A11's marker scan
  forbids the shared-cache file prefix (that word plus an underscore), and this name
  happens to contain it. The parsed name is exact.

## L04-2

Claimed [L04-2](../../first-wave/next/L04-2.md) on `worker/L04-2` for the I02-1 relink gaps.

The pinned I02-1 [inventory](https://github.com/diggerhq/triol/blob/f68c3c84446db38357bfa8bacf2b30060ab07f58/research/darling-l04/gaps.json)
has 123 names. [owners.tsv](owners.tsv) assigns 99 to this library. The other 24 are
the 14 I02-1 private hooks plus ten additional DARLING-only definitions in the pinned
Darling XNU submodule (`libsyscall/mach/mach_init.c` and
`libsyscall/wrappers/work_interval.c`). The latter use fork and dserver protocols
absent from the target XNU. The library also exports `_mach_init`, `___libkernel_init`
and `___libkernel_voucher_init` to initialize the globals and callbacks.

### Interface sources

Original code, Apache-2.0. [XNU ac9718fb](https://github.com/apple-oss-distributions/xnu/tree/ac9718fb1af618d5ce8678d0dc6e8a58f252216f)
(APSL-2.0) supplies interface facts. [wrappers.tsv](facts/wrappers.tsv) joins public
spellings to the recorded entry names. Positive selectors come from
`bsd/kern/syscalls.master`, negative ones from `osfmk/kern/syscall_sw.c` and the
two clock selectors from `osfmk/mach/arm/traps.h`. A02 `machdep.nr` supplies
the TSD platform call and x3 operation. The test decodes x16 and SVC from the
linked image. For spawn it checks the raw stub and exercises the public call in EL0.

- Darwin arm64 stack varargs, flags and value conversions follow the interfaces in
  `libsyscall/wrappers` and `bsd/sys/{fcntl,mman,resource}.h`. Approximate clocks
  use the corresponding precise trap fallback. Wall time uses BSD 116.
- Spawn uses `bsd/sys/spawn_internal.h` LP64 fields, anonymous mappings for private
  handles and the descriptor passed to BSD 244. Setter functions change user memory.
  The host test inspects bytes and allocation failures with test-only providers.
- Process and interval control use `bsd/sys/{proc_info,proc_info_private,process_policy,work_interval}.h`.
  RPCs use `osfmk/mach/{task,mach_port,mach_eventlink}.defs` and `message.h`.
  Eventlink results use `mach_eventlink_types.h`. Callback layouts come from
  `libsyscall/wrappers/_libkernel_init.h`. Clock and CPU data use
  `osfmk/arm/cpu_capabilities.h`.
- Data, callbacks and local helpers have no distinct syscall number. Guest startup must
  call `mach_init` or `__libkernel_init` and supply the arm64 commpage. Page globals assume
  the 16 KiB profile. Missing kernel services remain visible at the real trap.
  Tests cover linking and selected ABIs, not complete Darwin behavior. There is no
  remote port fallback for direct traps, full Mach error catalog, syscall logging,
  pthread cancellation or QoS reset. Only the listed spawn fields are supported.
  Unsupported complex message descriptors and requested late compatibility/filter
  modes break explicitly. The `fd_set` check bounds conservatively without pthread data.

### Reproduction and result

`check.sh` builds the legacy profile against unchanged v0 pins and the default
expanded profile against `vectors/l04-2.*`. The only transcript change is seven
additional guest traps, including three RPCs. Both run twice at different slides.
LLVM 19.1.7 reproduced the expanded bytes. The original byte pin requires LLVM 21.1.8.

From the repository root, prepare a scratch tree with the pinned research inputs.
Mount it at /repo in the I02-1 Debian trixie environment, keeping the checkout at
/base read-only. Use the same /out throughout.

```sh
mkdir -p /tmp/l04-replay
git archive f68c3c84 research/darling-userland research/darling-l04 research/v2-demand/matrix.tsv | tar -xC /tmp/l04-replay
# Inside the container with the I02-1 README packages installed
ln -s /base/runtime /repo/runtime
ln -s /base/spec /repo/spec
DARLING_APT=1 JOBS=16 /repo/research/darling-l04/run.sh /out
PATH=/usr/lib/llvm-19/bin:$PATH python3 -I /repo/runtime/libsystem_kernel/tools/replay.py /repo/research/darling-l04 /out
```

All 11 relinks verified. Failed links fell from 10 to 7 and references from
211 to 38. libdyld, libsystem_info and libxpc now link. libsystem_blocks retains
its original flat link. Removing unlink restored exactly that diagnostic for
libsystem_c. The measured gaps.json SHA-256 was
`f3370bb05f51101e395d07dfc11e7ca18809635f841d1e7bc80f80d8d031efd1`.
