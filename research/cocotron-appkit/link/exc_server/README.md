# Ghostty and the Mach exception server

Ghostty 1.4.0 ARM64 imports `_exc_server` at chained import 745, ordinal
6 (libSystem), nonweak. Breakpad’s `ExceptionHandler::WaitForMessage`
calls the stub at 0x1008efb8c from 0x100476778 after writing the minidump
and uninstalling its handler. Neither the main executable nor the bundled
Sparkle exports any of the three `catch_exception_raise*` C entry points.
This says nothing about private functions or other loaded providers.

The provider resolves the requested catcher through Darwin
`dlsym(RTLD_DEFAULT, name)` only after validation. A missing callback
aborts as in dynamic libsyscall. No fallback handlers are installed.
The loader in `runtime/start/guest/bound.h` at 500aa2e3 only recognizes
opened image handles. A guest with real catchers still needs default-scope
lookup. Binding the import alone cannot demonstrate exception handling.

## Reproduce

Run on Linux with Clang, LLVM and LLD (tested on 21.1.8). The output
directory must be new. The optional inputs are the two thin ARM64 images
whose SHA-256 values are recorded in `integration/ghostty/baseline.json`
and a glibc AArch64 prefix containing lib/ld-linux-aarch64.so.1 and
lib/libc.so.6 for qemu-aarch64.

```sh
here=research/cocotron-appkit/link/exc_server
work=$(mktemp -d)
python3 -I "$here/check.py" "$work/test" --images "$MAIN" "$SPARKLE" --arm-glibc "$ARM_GLIBC"
```

Without optional arguments the check builds the Mach-O object, verifies
the exact strict-link failure without providers and runs native ELF tests.
The test executables export real callbacks through the dynamic symbol table.
They check all IDs, descriptor types, every truncation of representative
messages, variable lengths, full ARM state, reply routing, callback errors,
MIG_NO_REPLY and missing callbacks. ARM64 ELF tests exercise argument
passing and dynamic dispatch under QEMU. They do not boot the Darwin guest.

## SDK replay

Use the existing SDK without rebuilding it. Confirm the two direct providers
with the following isolated strict link. Substitute the actual provider of
`_abort` if the SDK puts it elsewhere.

```sh
sys="$SDK/usr/lib/system"
python3 -I "$here/check.py" "$work/sdk" --providers "$sys/libdyld.dylib" "$sys/libsystem_c.dylib"
llvm-nm -m "$work/sdk/link-probe.dylib"
```

For ordinal 6 add **only** `$work/sdk/exc_server.o` to the existing
libSystem.B.dylib umbrella link and include `_exc_server` in any explicit
export list. Keep the provider inputs and all existing reexports, including
the separate file-call kernel image. Use a fresh output overlay with the
same install name. Verify direct linkage in the overlay before re-running
the pinned Ghostty binding check.

```sh
llvm-nm -gjU "$OVERLAY/usr/lib/libSystem.B.dylib" | grep -x _exc_server
printf '%s\n' 'extern int exc_server(unsigned *, unsigned *);' \
  'int (*entry)(unsigned *, unsigned *) = exc_server;' 'int main(void){return !entry;}' |
  clang --target=arm64-apple-macos14 -ffreestanding -x c -c -o "$work/import.o" -
ld64.lld -arch arm64 -platform_version macos 14 14 -Z -undefined error \
  -fixup_chains -no_uuid -adhoc_codesign -pagezero_size 0x4000 "$work/import.o" \
  "$OVERLAY/usr/lib/libSystem.B.dylib" -o "$work/import"
llvm-nm -m "$work/import" | grep '_exc_server (from libSystem)'
```

The link probe is diagnostic only. Never ship the tests or their catchers.
The SDK provider link, guest dispatch and Ghostty launch require separate
validation. The object exports only `_exc_server` and needs `_abort` and
`_dlsym`. A dependency-free libsystem_kernel link cannot absorb it alone.

## Wire contract and provenance

Original Apache-2.0 code. Public interface observations from
darlinghq/darling-xnu 45136fd13d19159d3486cddce2d354710b2456fb
(APSL-2.0 and per-file notices), osfmk/mach/exc.defs, mach_types.defs,
arm/thread_state.h, arm/ndr_def.h, mig_errors.h and libsyscall/mach
exc_catcher interfaces. The exc.defs SHA-256 is
`39da6746d5f8969f9954c52607acc52f0518f917091394d9d5a2240fd5aebaf0`.
Local preprocessing for arm64-apple-macos14 and migcom confirmed the
message layouts. Ghostty observations use the MIT release pinned in
research/v2-targets/corpus.json. No third-party sources, generated MIG
files, SDK material or binaries are included.

IDs 2401–2403 carry up to two signed 32-bit code words. State forms have
up to 1296 natural words. Callers provide aligned, disjoint buffers for
the declared request (at least the header) and maximum reply for that
routine. The demultiplexer assumes native NDR, no token extensions, and
trusted catchers respecting their output capacity. Oversized reported
counts produce MIG_ARRAY_TOO_LARGE. Exception port setup, kernel delivery,
right cleanup, other MIG subsystems and mach_exc 64-bit codes are outside
this object.
