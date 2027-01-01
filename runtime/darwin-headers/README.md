# I03-1 · Darwin base headers

SDK-free compile profile for thin arm64 macOS 14. No runtime, link or deployment
claim. From the repository root, with Clang 19 and Python 3.10+:

```sh
h=runtime/darwin-headers
gen=$(mktemp -d)
python3 "$h/generate.py" "$gen"
clang -target arm64-apple-macos14 -nostdlibinc -isystem "$h" -isystem "$gen" -fsyntax-only file.c
"$h/check.sh"
```

The checked-in SYS_* list is reproducible from L04. The generator maps the
enabled macOS build switches of Libc-1752.120.2 to libc-features.h. The
flags table records a release build subset, in addition to I03's flags.
Empty lists keep the I03 defaults. Xcode linkage, generated Libsystem
config, Apple compiler extensions and non-default variants are outside this
profile. Keep Libc's local include directories first, then these two system
directories, then the merged OSS include tree. Otherwise Libc's include_next
can encounter another copy of its own sys/cdefs.h.

The offline probe uses A02 and the L05-2 layout vector (identical to
e214f1b5da130a5d854ca36b01f553e00240628d). Only the unowned stdio and time
declarations come from L05-2 test headers. Pass a swept include directory
to check the actual filtered release declarations instead. Three mutants
must fail by name. Availability, Swift and bounds annotations are partial
compile-time shims. The pthread surface only supports consumers of opaque
types and direct TSD access. It cannot build pthread internals. The TSD slot
and pointer munging conventions need guest confirmation.

## Full sweep

Requires Docker or Podman on Linux, network and the I03 git object. No
Apple SDK. The scratch launcher preserves the original source selection,
I01 filtering, compile/link outcomes and object verification. It augments
only the compiler arguments (first Xcode target wins for duplicate units).
Use an empty output directory outside the checkout. A failed threshold
returns nonzero after writing the evidence.

```sh
git fetch origin worker/I03
out=$(mktemp -d)
runtime/darwin-headers/sweep.sh "$out"
runtime/darwin-headers/check.sh "$out/sdk/usr/include"
```

Inspect table.json, table.md, inventory.json and logs/ in the output.
The verifier must reject inflated.json. Keep downloaded sources, objects
and logs out of git. The checked-in table contains only derived metadata.

## Remaining compile barrier

With the cleaned release in `$out`, isolate the first pthread failure using
only its internal umbrella header:

```sh
printf '#include "internal.h"\n' | clang -target arm64-apple-macos14 -nostdlibinc \
  -isystem runtime/darwin-headers -I"$out/clean/libpthread/src" -fsyntax-only -x c -
```

The missing `src/types_internal.h` is classified as `APPLE_NON_OPEN_TERMS`
in `logs/scan-libpthread.json`. It is the first dependency of that umbrella
after target selection. An independently authored internal layout with
offset checks is needed before the remaining units can be evaluated.

The loader and libdyld are distinct configurations. In the dyld loader
glob, BUILDING_DYLD enables external state handling in
`ExternallyViewableState.cpp`, exposing the missing `libproc_internal.h`.
The old sweep could compile this file with that path disabled.
