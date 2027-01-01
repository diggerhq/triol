# L08 LLVM runtimes

Run `runtime/llvm-rt/check.sh` on Linux with Python 3.12+, clang/clang++,
ld64.lld and LLVM tools 19.1.7, Cargo and Rust 1.85+. The script prints its
temporary output path. Use a dedicated `L08_OUT` directory to retain it,
`L08_CACHE` to reuse a verified release archive and `JOBS` to limit parallelism.
For split Clang packages set `CLANG_RESOURCE_DIR` to the directory containing
the compiler's builtin include directory.

The recipe checks the release SHA-256, extracts the paths in pins.json and
uses policy/imports (I01) to stage and verify the selected tree before building.
Find the per-file SPDX, notices and provenance in OUT/third_party/llvm-runtimes.
OUT/lib contains four unsigned thin arm64 macOS 14 dylibs. Their compatibility
and current versions are provisional 1.0.0. libc++ re-exports all of libc++abi
including four symbols outside the upstream indirect list. LLVM 19 lld emits
both a load ordinal and a re-export command. Header declarations, object layouts
and the libc++ site options still need reference-host validation.

## What the check proves

The host checks install names, dependencies, platform, compact unwind sections,
compiled DWARF and compact decoding routines, supplied exports and the exact
libSystem import inventory. tests/check.py links two clients against the built
libraries. The same assembly saves LR across a throw in both. Only the positive
has CFI, forcing a DWARF fallback inside a program with compact unwind entries.
The negative must have zero encoding at the bridge. The test loader checks
names only and must reject a missing pthread_create. Its simulated umbrella
uses real unwind and builtin exports plus the declared system names.
The generated TAPI lists have no executable code.

## First guest blocker

Both clients go to the A12 planner with real C04 libSystem. The build check
recognizes the recorded unsupported result separately from a successful plan.
Reproduce without LLVM runtime dependencies after check.sh, from OUT:

```sh
target/debug/tplan --main /bin/weak --image /bin/weak=weak \
  --image /usr/lib/libSystem.B.dylib=libSystem.B.dylib \
  --slide /usr/lib/libSystem.B.dylib=0x10000000
```

Exit 2, weak_definition_coalescing. See tests/weak.c. L02 must resolve weak
definitions and re-exports. C04 needs the umbrella and real providers including
pthread, TLV, allocation, stdio and dyld unwind lookup. No fake runtime entry
points are installed. No T0 UNSUPPORTED trap has been observed.

Guest grading is **blocked**. A reference owner must build tests/probe.cpp
and tests/bridge.S together with C++17 on the approved Mac, once normally
and once with -DNO_UNWIND, then capture both and replay those exact binaries
in the guest. Positive intent is stdout `caught Derived 42` plus LF, exit 0.
Negative intent is termination before the catch. Neither is a measured Mac
result. Compare status, signals and streams against the captures and reject
any unsupported trap. Linux outputs are cross-link evidence only.
