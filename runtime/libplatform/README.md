# L06-1: libsystem_platform

An original arm64 Mach-O `/usr/lib/system/libsystem_platform.dylib`, plus
`libplatform_core.a`, the import-free part for C04's protected libSystem.

| Part | Sources | Imports |
|---|---|---|
| core (`libplatform_core.a`, also in the dylib) | `src/mem.c`, `src/sync.c`, `src/setjmp.S`, `src/sys.S` | nothing (raw `svc #0x80` for sigprocmask 48, ulock_wait 515, ulock_wake 516) |
| ext (dylib only) | `src/simple.c`, `src/signal.c`, `src/alloc.c`, `src/sigtramp.S` | `___error ___mmap ___munmap ___sigaction ___sigreturn ___write_nocancel` from L04's libsystem_kernel |

Exports: public `memmove memcpy bcopy memset bzero __bzero memcmp bcmp memchr memccpy
memmem memset_pattern{4,8,16}`; `_platform_*` mem and string routines; `os_unfair_lock_*`;
`_os_once`, `_os_alloc_once` and its table; `OSAtomic*` (arith, logic, CAS, test-and-set,
Enqueue/Dequeue), `OSMemoryBarrier`, `OSSpinLock*`, `spin_lock*`; `_setjmp _longjmp setjmp
longjmp sigsetjmp siglongjmp`; `__platform_sigaction`; `_simple_*`; `ffs* fls*`. Public
`str*` stay with libsystem_c (it calls the `_platform_str*` here).

The export list is the union of `imports/libsystem_c.txt` (40 names L05's libsystem_c
imports from this image), `imports/jq-memory.txt` (jq's 8 non-malloc memory imports) and
`imports/e04-demand.txt` (23 E04-demanded names owned here; `memset_s` is libsystem_c's).

## Check

    sh runtime/libplatform/check.sh

Needs clang/lld/llvm 19, qemu-aarch64 (qemu-user) and qemu-system-aarch64 plus the Rust
toolchain for the C06 guest (the `tirol-ci` image has all of them). `tools/check.py` alone
(without `--guest`) runs everything but the guest.

- build twice (reproducible), inspect: arm64 dylib, install name, only
  `LC_LOAD_DYLIB libsystem_kernel`, imports exactly the six L04 names, core archive
  imports nothing.
- resolve: every name in the three lists is in the export trie, and a real `ld64.lld`
  link of an object referencing all of them succeeds. Negative: images built with
  `-unexported_symbol _memset_pattern16` / `__platform_strlcat` are each named by both.
- host vectors: the sources compiled for aarch64 Linux with `tests/sys_fake.c` (recording
  fakes of the system interface) in place of `src/sys.S`, run under `qemu-aarch64`;
  `tests/host.c` prints one line per vector, trap vectors run one per process and must
  end in the library's `brk` with the expected reason. Expected: `vectors/host.txt`.
- mutants (must fail the named vector): `L06_1_MUTANT_MEMMOVE_FORWARD` (overlapping
  memmove copies forward), `L06_1_MUTANT_UNLOCK_ANY_OWNER` (unlock by a non-owner does
  not trap), `L06_1_MUTANT_LONGJMP_ZERO`.
- C06 guest (`tests/guest.py`, temporary build only): C04's provider relinked with
  `-force_load libplatform_core.a`, `tests/caller.c` runs memmove (both overlap
  directions), memset_pattern16 and friends under the C06 kernel at both slides. Negative:
  the forward-memmove core exits with the overlap check's line; a provider without the
  core is refused with UNRESOLVED_SYMBOL.

## Contracts

- **Lock word** (shared with L06, runtime/libsystem_kernel side and docs/decisions.md):
  owner = mach thread self port from TSD slot 3 (bit 0 set); waiter clears bit 0 and
  calls ulock_wait(UL_UNFAIR_LOCK | ULF_NO_ERRNO); the unlocker wakes when bit 0 is
  clear. With no TSD or slot 3 empty the owner is `0xfffffff1`. An even port traps.
- **Re-export for L06** (#211 exports os_unfair_lock itself): both images use the same
  word format, so a lock taken by one may be released by the other. libSystem's
  aggregate should re-export `os_unfair_lock_*` from exactly one image; this ticket
  proposes libsystem_platform (as on Darwin) and leaves L06's copy in place until the
  coordinator picks.
- **Traps**: `brk #0x6101` with the reason in x0 (`src/platform.h` TRAP_*).
- **jmp_buf**: 192 bytes, Tirol's own layout (see `src/setjmp.S`), fp/lr/sp not mangled.

## Limits and stubs

- ASL (`_simple_asl_*`): no transport; messages are dropped. Stub.
- `_simple_*` formatting has no floating point (`%f` is echoed literally).
- `_sigtramp` and `__platform_sigaction` are checked against fakes only; no Tirol kernel
  delivers signals yet.
- ulock/sigprocmask calls are checked against fakes; contention is simulated, not run
  with two real threads.
- `ld64.lld` has no `-r`, so the C04 object is an archive: link with `-force_load`.

## Import list derivation

`imports/libsystem_c.txt`: L05 built at `worker/L05` 4da6297 with its own
`runtime/libc/build.sh` (libsystem_c.dylib sha256 9923d653…c8bb, matching L05's
evidence), then `llvm-objdump --macho --bind --lazy-bind --weak-bind` rows whose dylib is
libsystem_platform, unique names.
