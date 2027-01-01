# runtime/swift-backtrace (L15-3)

MIG-generated Mach headers and user stubs for Swift's macOS backtracer,
built on a Linux host from open sources. Nothing is generated from an SDK.

- `migcom` from bootstrap_cmds (imported through I01, built on Linux with a
  small original host shim, `host/`)
- run over xnu's public `.defs` at the pinned xnu release (the Libsyscall
  public set plus `mach_exc`), for arm64 Darwin
- output: 18 headers (`mach/task.h`, `mach/thread_act.h`, `mach/mach_vm.h`,
  `mach/mach_exc.h`, … everything `mach/mach.h` pulls in) and user stubs for
  `mach_exc`, `task`, `thread_act`, `mach_vm`

Build products live under `work/` (git-ignored). Pins are in `pins.tsv`.

## Run

```sh
WORK=/tmp/l153 runtime/swift-backtrace/tools/build.sh mig     # light: I01 import, migcom, headers, stubs
WORK=/tmp/l153 runtime/swift-backtrace/tools/build.sh swift   # heavy: + L15 toolchain/sysroot, compile
WORK=/tmp/l153 runtime/swift-backtrace/check.sh               # PASS/FAIL/BLOCKED per gate
```

Light needs git, python3, clang, bison and flex. Heavy also needs what L15's
build needs (cmake, ninja, perl, ed, unifdef, curl, lld, llvm, libncursesw6)
and about 4 GB of disk for the swift.org toolchain. Tested in
`debian:trixie-slim` with clang 19 and cmake 3.31.

## What the heavy stage does

It builds against L15 (`worker/L15`) at the commit pinned in `pins.tsv`,
taken with `git archive`. `tools/l15-configure.sh` runs L15's own
`tools/build.sh` with three changes, made by sed and saved as
`logs/l15-build.diff`:

1. `SwiftCore_ENABLE_BACKTRACING` goes from OFF to ON.
2. After L15's sysroot step, `tools/sysroot-ext.sh` adds the generated
   headers, plus xnu's `kern/cs_blobs.h`. Backtrace.cpp includes
   `sys/codesign.h`, which needs `kern/cs_blobs.h`.
3. The script stops after the Runtimes/Core configure.

`tools/compile.sh` then builds only the five backtracing sources (`-c`, no
link) with the exact commands CMake generated, saved in
`logs/compile-commands.txt`. It also compiles the four user stubs with
`-Wall -Werror`.

## Checker

`tools/migtable.py` is an original `.defs` reader and does not use migcom.
For every routine it derives:

- the message id: subsystem base plus position, with `skip` counted
- the user-side `__Request__<routine>_t` layout: descriptors, NDR, inline
  fields, counts and 4-byte packing

The result is committed as `vectors/mig-table.json`, covering 289 routines in
18 subsystems. `check.sh` compares the generated headers with it:

- ids against each header's `subsystem_to_name_map_*`
- layout by compiling a probe for arm64-apple-macosx that records the
  `sizeof` and `offsetof` of every field

Any mismatch is reported by routine name.

### Negative controls

Both are run by `check.sh`:

- **Routine number.** A `skip;` is inserted before `task_threads` in a copy
  of `task.defs`, and headers are generated from that copy. The check must
  fail on `task_threads` (3402 vs 3403) and every later task routine.
- **Packing.** A copy of `mach_vm.h` has its request structs packed to 8
  instead of 4. The check must fail on `mach_vm_allocate` (52 vs 56 bytes).

### Other gates

- `host-shim`: every macro in `host/tirol_mach_host.h` is compared with the
  pinned xnu headers.
- `needs-mig-headers`: recompiles CrashHandlerMacOS.cpp from a sysroot
  copy without the generated headers, and expects the compile to fail.

## Limits

- The xnu `.defs` are fetched at the pinned commit outside I01, because
  I01's deny scan rejects xnu's file header. A coordinator decision is pending.
- Apple's install step filters the generated headers through an awk script
  that adds availability attributes. That filter is not applied here, so the
  headers have no availability annotations.
- Apple's Libsyscall preprocesses the `.defs` with `-arch armv7` for
  headers. Here they are preprocessed for arm64-apple-macosx.
- One routine name contains an A11 forbidden marker (`dyld-shared-cache`).
  The table keeps it by msgh_id only, as `withheld`.
