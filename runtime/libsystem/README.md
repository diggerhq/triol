# runtime/libsystem: guest C library (C04)

A small, original arm64 Mach-O dylib that a Tirol guest loads in place of
`/usr/lib/libSystem.B.dylib`. It has one flat image: no re-exports, no dependencies and
no shared cache. It does no forwarding to a host library.

| Export | Does |
|---|---|
| `___chkstk_darwin` | Touch the proposed stack span without changing SP |
| `_write` | BSD 4 |
| `_getpid` | BSD 20 |
| `_exit` (C `exit`), `__exit` (POSIX `_exit`) | BSD 1, then `brk #0xc04` if the kernel ever resumes it |
| `___error` | address of the calling thread's `errno` |

Source: `src/libsystem.S` (hand-written assembly, about 40 instructions). Binaries are built
under `build/` and never committed; `vectors/v0.json` pins their sha256 for LLVM 21.1.8.

```sh
runtime/libsystem/check.sh            # everything; exit 0 = pass
python3 -I tools/run.py --out build   # build, inspect, plan, guest run, inventory
python3 -I mutants.py                 # 20 planted bugs, each must fail
python3 -I tools/run.py --out build --write-vectors   # re-pin (review the diff)
```

Needs python3, clang, ld64.lld, ld.lld, llvm-objcopy, llvm-objdump and llvm-nm (LLVM 21.1.8 tested),
qemu-aarch64, qemu-system-aarch64 (11.1.2 tested) and cargo (it builds `runtime/plan`'s `tplan`).

## Conventions

- **Raw side (A02 facts):** `mov x16, #n; svc #0x80`. On success PSTATE.C is clear and x0
  is the result. On failure C is set and x0 holds a positive errno.
- **C side:** on carry set, the low 32 bits of x0 go to the thread's `errno` and the call
  returns -1. On carry clear, x0 is returned unchanged and `errno` is left alone. A value
  in Linux's -4095..-1 range is not treated as an error.
- **Per-thread errno (Tirol-defined, not Darwin's TSD layout):** if `TPIDRRO_EL0` is 0,
  the thread is the initial thread and `errno` is a private static word in `__DATA`.
  Otherwise `TPIDRRO_EL0` is the address of a 16-byte aligned thread block set by the
  kernel, and `errno` is the `int` at offset 8.
- The C01 arm64 caller supplies a byte count in x9 (0x1030 in the observed
  frame) and adjusts SP after the call. The stack probe reads every 4096
  bytes and the exact endpoint. It uses only x16, x17 and condition flags.
  Zero length does no access. The other exports leave SP and x18 alone.

## What the check proves

| Step | Evidence |
|---|---|
| build | Two links give identical bytes. A dylib with an undefined symbol (host forwarding) does not link. |
| inspect | llvm-objdump and llvm-nm report an arm64 `ALL` dylib with ID `/usr/lib/libSystem.B.dylib`, no `LC_LOAD_*`, `LC_REEXPORT_DYLIB`, rpath or dylinker, `NOUNDEFS`, and exactly the six exports. |
| abi | A02's independent decoder (`spec/arm64/decode.py`) reads each stub's words: `movz x16,#n` with n from `spec/arm64/facts.json`, `svc #0x80`, then `b.hs` to the error tail and `ret`, or `brk` for exit. |
| plan | A12's `tplan` binds the demo executable's six imports to this library by install name at slides 0x48000000 and 0x4c000000. A missing symbol (`_printf`), a wrong install name and an absent library each fail. |
| guest | QEMU virt TCG (cortex-a57) loads the library's segments at the planned addresses. An EL0 driver calls the original five exports at the bound addresses, and each `svc #0x80` traps to a fake EL1 kernel. The serial transcript must equal `vectors/v0.txt` at both slides. |
| inventory | `inventory/jq-1.8.2-macos-arm64.unresolved.json`: A03's 135 jq imports against these exports, with C02's family and blockers. |

The separate stack test extracts the linked probe instructions from the
Mach-O text section. An original arm64 caller under QEMU user mode checks
a zero request, the C01 frame size, three writable 16 KiB pages and register
preservation. Crossing an unmapped 16 KiB guard between two mapped regions
must fault at 0x807000 even though the endpoint is accessible. A no-op
returns instead. A 0xc030-byte request reaches 0x808000 after all full
strides and must fault at 0x807fd0 on its final 48-byte step. Rounding
the size down to 0xc000 skips this read and returns. The runner checks
both SIGSEGV and the exact guest si_addr from QEMU's -strace output.
This checks the instruction sequence in isolation. The private C07 run
reaches symbol binding only.

The guest run covers the following (`vectors/v0.txt`):

- Stable positive getpid.
- Exact bytes on stdout and stderr.
- EBADF (fd 99 and -1), EFAULT and EINVAL become -1 plus errno.
- A zero-length write returns 0 and keeps errno.
- Scripted raw results: C=1 with 78, 35, 1 and 0x7fffffff become -1 plus that errno. C=0
  with all-ones, -4095 or a 33-bit x0 is returned as-is with errno untouched.
- B02's recorded raw outcomes (`kernel/bsd/vectors/v0.json`, 7 rows) give the expected C
  results with matching arguments.
- Two thread blocks and the main thread keep separate errno values, and neighbouring
  words stay untouched.
- x18, x19..x29 and SP are preserved with a stale carry on entry.
- Every library trap comes from the library's `__text`, and the library makes no control
  calls.
- exit(37) ends launch 1. `__exit` passes the full x0, and the kernel keeps the low 32
  bits (0x125).
- A kernel that resumes after exit meets `brk #0xc04` in the library, not a return.

## Limits

- **Only six names.** jq needs 135 names, and 132 of them are unresolved here
  (`inventory/`). Every missing strong import fails the whole load in A12. Nothing is
  stubbed, and nothing claims success.
- `_exit` is C `exit`, but it does not run `atexit` handlers or flush stdio, because
  neither exists yet. Once they do, `exit` must run them before BSD 1.
- The guest kernel is a **test fake** (`harness/kernel.c`), not Tirol's kernel, and it
  runs with the MMU off. The integrated run needs B01, B05 and a loader (C03/C05).
- Nothing sets `TPIDRRO_EL0` yet. The thread-block convention needs a kernel and startup
  owner (see the PR's child tickets).
- No Mac comparison. The errno and return conventions come from A02's source-derived
  facts, not from an observation.

## Provenance

Original code written for this ticket by Claude (OpenComputer thread), Apache-2.0
(`PROVENANCE.json`). Facts come from `spec/arm64` (A02) and the Arm ARM (TPIDRRO_EL0, BRK,
ESR EC 0x15/0x3c). No Apple or libsyscall source was opened in this thread. LLVM and
QEMU are host tools and are not committed.

## Thread-local storage in the protected provider

`build-protected.sh` links L01's guest code into the same image as C04-3 stdio.
The isolated C04 inventory and its pinned library still describe only the base
assembly. Run `sh runtime/libsystem/tests/tlv.sh` to link an arm64 TLS client and
check that hiding either `__tlv_bootstrap` or `_tirol_tlv_register` breaks the link.
The protected provider now includes L01's 256 KiB zero-fill arena.

A12-1-1 must bind each descriptor to this provider. A12-1-2 must call its
registration function after fixups and before initializers. Calling the original
bootstrap without registration still stops with `tlv_unregistered_image`.

To reproduce the combined test in a disposable checkout of #400 at eba285fe
(includes #399 at 2810da00), run `bash runtime/start/check.sh` once. In that
checkout's `runtime/start/fixtures/tlv.sh`, immediately before compiling the
dependency with `-DDEPENDENCY`, insert the following line with the absolute
path to this checkout. Leave the negative provider build unchanged.

```sh
sh /path/to/this/checkout/runtime/libsystem/build-protected.sh "$out"
```

From that checkout's `runtime/start`, run:

```sh
out=$(mktemp -d)
ln -s "$PWD/target/c05-run/build" "$out/build"
python3 -I tools/tlv.py "$out"
```

On the combined tree, registration preceded the first initializer and the
dependency and main saw initialized and zero-fill values (exit 37). Missing,
late and removed registration each stopped with `tlv_unregistered_image`.
This exercises synthetic callers only. The full jq import set and L01-2
independent guest evaluation remain separate.

## Reproduce the jq data import boundary

With LLVM and the pinned #443 I07 snapshot available locally, run from the root:

```sh
git fetch origin refs/pull/443/head
bash runtime/libsystem/tests/rune-route.sh
```

The tiny arm64 caller references the data symbol `__DefaultRuneLocale`.
The direct C04 link fails, and the same caller links against the scratch
umbrella with the ordinal still pointing at libSystem. The #443 interface
describes #229's L05 exports only. It supplies no executable implementation.
Planning that caller against the normal provider gives `unresolved_symbol`.
Against the scratch umbrella A12 reports `reexport_dylib` before binding.

For guest adoption, L02/A12 must resolve re-exports with the original
ordinal and C03 must validate the final provider address. Stage the real
L05 image and its dependencies before checking the in-memory locale data
and rerunning #487. The protected default stays unchanged. A fake data
object cannot satisfy inline ctype table reads.
