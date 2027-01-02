# Ghostty CommandLine argument handoff

This isolated test checks Ghostty 1.4.0's strong Swift.CommandLine imports
at ordinal 24 against the export trie of the source-built L15 library.
The pinned ARM64 client calls argc and unsafeArgv before ghostty_init
(0x10000250c and 0x100002518), then again before NSApplicationMain
(0x100002530 and 0x100002538). The third getter, arguments, is checked
for export only.

## Argument path

1. [C05](../../../../runtime/start/guest/start.c) validates the argument
   block and passes ProgramVars as constructor argument five. With lookup
   and vars enabled, [install_lookup](../../../../runtime/start/guest/lookup.h)
   writes the count, vector, environment and basename to the libdyld cells
   selected by [the planner](../../../../runtime/start/src/dyld.rs).
2. The pinned [Darling libSystem initializer](https://github.com/darlinghq/darling-libsystem/blob/1b0507057a4d0fc820a55be0f2274589aa67be22/init.c#L291-L372)
   passes the same record separately to kernel and libc initialization.
   In [the L04 build](../l04.sh), [compat.S](https://github.com/diggerhq/triol/blob/4ba397a828f0b255803c00224e4f7de4b8b72c3f/runtime/darling-compat/compat.S)
   drops the host callbacks and moves x4 to x3. [`__libkernel_init`](https://github.com/diggerhq/triol/blob/f8240ddce06d35a904e6fde3f7a890c116bf2394/runtime/libsystem_kernel/src/public.h#L156-L160)
   stores callbacks and calls mach_init. It does not publish argv.
   In full615.dylib (SHA-256 `1a0448fc73aab963e6fda27c733102b5d752b6d35144275ffb600ec7f87694c5`),
   the adapter at 0x2510 branches to 0x14bb8. The first trap call at
   0x14bc8 is task_self_trap. This is a static trace of the pinned build.
3. [Darling libc](https://github.com/darlinghq/darling-libc/blob/e3e74289b2435b4d8367765d21eac1c2a39220ed/sys/_libc_init.c#L54-L56)
   calls `_program_vars_init`. The dynamic crt_externs.c accessors return
   the original cell addresses. Swift's [Darwin helper](https://github.com/swiftlang/swift/blob/92e53ed5986fdf5c873876b5fb2ea6e0e4143eda/stdlib/public/CommandLineSupport/CommandLine.cpp#L171-L180)
   dereferences them in the absence of a process override.
   [CommandLine](https://github.com/swiftlang/swift/blob/92e53ed5986fdf5c873876b5fb2ea6e0e4143eda/stdlib/public/core/CommandLine.swift#L29-L72)
   caches the vector once and recounts its entries through the first null
   on each argc access. An empty string still counts.

## Reproduce

Use a checked [L15 build](../../../../runtime/swift/README.md), the
[Ghostty cache](../../../../integration/ghostty/README.md), LLVM 21.1.8,
QEMU user mode 11.1.2, Python 3 and a fresh directory outside the checkout.
From this directory with SWIFT_WORK set to the absolute L15 work directory:

```sh
scratch=$(mktemp -d)
curl -fsSL https://raw.githubusercontent.com/darlinghq/darling-libc/e3e74289b2435b4d8367765d21eac1c2a39220ed/sys/crt_externs.c -o "$scratch/crt_externs.c"
python3 -IB check.py "$scratch/test" \
  "$SWIFT_WORK/install-core/lib/swift/libswiftCore.dylib" "$scratch/crt_externs.c"
```

Append `--thin /path/to/ghostty-arm64` for an extracted pinned slice.
Keep all generated files out of the guest store. Original Apache-2.0
test code. The external Darling libc file (APSL, pinned by hash) and Swift
library are local test inputs only.

## Replay and limits

The L15 build from the Swift 6.4.4 pins passed P1–P9 and N1–N5. SHA-256
`eed82ef39a367d4ef386b5e6c9f96fdd21a6efbd158b3b4e5958f04886308817`
exported argc at 0x2dc514, unsafeArgv at 0x2dc574 and arguments at 0x2dc63c.
The test gets the offsets from each build. It embeds the original linked
instructions, supplies zero-filled globals and binds only the two CRT
accessors and a single-threaded dispatch_once_f recorder.

The Linux ARM64 caller uses synthetic store and launch records. It runs
C05's tstart_c and lookup installation with test-owned libdyld cells.
Its constructor passes the received ProgramVars directly to the pinned
Darling `_program_vars_init`. The test main checks cell and vector identity,
the empty argument, environment, basename and terminator. Swift reports
3, 2 and 3 after truncating and restoring argv while the CRT count stays 3.
The replacement control changes the CRT vector after the cell checks and
before Swift's first access. The three pointers and terminator are identical.
The count must still be 3 for the separate identity check to return 77.

| Input | Expected and observed exit |
| --- | --- |
| Original vector | 0 |
| Redirected argv cell | 71 |
| Missing terminator | 102 |
| Shortened vector before first Swift access | 74 |
| Different vector with the same three pointers and terminator | 77 |

This isolates the handoff. It skips the Darwin loader, the libSystem
initializer chain, L04 traps, real dispatch synchronization, Swift array
construction and Ghostty execution.
