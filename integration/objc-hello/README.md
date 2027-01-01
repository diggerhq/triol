# Foundation-free Objective-C hello

Claimed [R01-1](../../first-wave/next/R01-1.md) on `worker/R01-1`.

Run from the repository root with the [Linux toolchain](../../docs/linux.md),
LLVM 19 or 21 including libc++ headers, and the [R01 build inputs](../../runtime/objc/README.md).

```sh
integration/objc-hello/check.sh --reproduce-stop
integration/objc-hello/check.sh
```

The first command checks the known refusal on three fresh boots of one
ELF and one boot of the selector mutant. It also requires a separate
diagnostic boot to name libobjc and FlatLookup. Exit 0 here means the
blocker reproduced. The second command requires actual guest success.
Both print a temporary directory containing the binaries and A08 logs.
Set R01_NCSA_CACHE to the directory of pinned headers for offline use.

The build generates minimal TBDs from llvm-nm definitions of R01 and
C04. C06 hardcodes the store and launch sequence, so the harness changes
the library path and selects launch 1 in a temporary kernel copy.
All three C06 library filenames point at the same unmodified R01 image.
The guest uses C05 startup, not a replacement runtime. C05's linkedit
rounding applies to the two programs and libSystem only.

## Expected result

The spec-derived stdout is `Hello, Tirol!\nGreeting: 1\n`, with empty
stderr, status 0 and clean teardown. The JSON vectors preserve the write
boundaries from runtime/stdio. No Mac capture has been made.

Hiding dispatch in a relink of R01 must fail the consumer link by name.
With WRONG_SELECTOR the category overrides a different method, leaving
the base greeting in place. The harness checks the method symbols and
requires the mutant to print `base` on a successful guest run. While
blocked, only a host vector tests that A08 rejects this output.

## First stop

[Local evidence](evidence.txt) on main 72d960ac. R01 builds a two-level
dylib with `-undefined dynamic_lookup`. The first rejected bind is
`_swift_release` (ordinal -2). [A12](../../runtime/plan/README.md)
explicitly refuses that combination before mapping. R01 should link to
explicit providers or coordinate support with A12/L02. No evidence yet
of execution in main, Objective-C registration or correct guest output.
