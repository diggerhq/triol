# N01 Foundation and AppKit

Use the [decision table](DECISION.md) to choose starting points for porting.
Both Darling forks lead on the shared header profile. They can share the
Foundation header tree. I04's proposed Foundation choice agrees, but its
measurement includes Swift and uses a different denominator. The upstream
Cocotron pair is the fallback to investigate if mixed licensing prevents reuse.
See [NOTICE](NOTICE) before any import.

## Replay

From the repository root on Linux run

```sh
research/foundation-choice/check.sh
JOBS=16 research/foundation-choice/reproduce.sh
```

The first command needs Python 3.10+ and sha256sum. It checks the raw inputs,
recomputes both JSON summaries and the Markdown decision byte for byte, then
requires rejection of an inflated class count, removed object symbols and an
edited recommendation. It tests category exclusion and app deduplication.
The second command also needs Git, network access, GNU cp, Clang and llvm-nm
(measured on x86_64 Linux with Python 3.12.3 and LLVM 21.1.8). It fetches
into a new temporary directory, scans and compiles from scratch and compares
the actual names and per-file results before running the offline checks.
Compiler versions and first diagnostics are part of the evidence. The printed
scratch directory retains the sources, objects and raw build.json locally.

## What a count means

* E04 matrix.tsv supplies system Foundation and AppKit binds. Each app counts
  once per class name across class and metaclass binds and once per C name.
  Swift, ivars, selectors and undefined-only imports are outside this score.
* tools/scan.py looks for literal interfaces and implementations outside
  comments and categories. It can miss macros or include disabled code.
  C header hits are identifiers, including uses. Neither scan proves behavior.
* tools/compile.py tries the C, C++ and Objective-C family files under the
  configured roots, excluding test, example, tool, service and nested submodule
  directories. It uses a common arm64-apple-macosx11 profile with public
  Apple objc4-951.7 headers first, candidate includes and Darling's open
  header tree. No Apple SDK. The flat header map resolves basename collisions
  by first match. See candidates.json for flags, companion Foundation headers,
  stack components and absent candidates. Apportable has no AppKit tree.
* This tests individual files, including alternatives that a native build
  may disable. It does not run upstream build systems. In particular GNUstep
  lacks target-generated config.h and GSConfig.h here. Reassess with those
  files before drawing conclusions about a configured GNUstep build.
* A compiled hit requires a thin arm64 MH_OBJECT and an exact external
  definition from llvm-nm. For a class we require the class symbol. We pool
  the listed stack's objects, including possible re-exports, and deduplicate
  names. See results/build-files.tsv for first errors and demanded definitions
  and results/coverage.json for the highest-demand missing classes. A defined
  symbol may be a stub, private, unlinked or unreachable. The score measures
  porting potential only.

## Integration boundary

At main 9a5c5e4 the following prerequisite checks both exit 128.

```sh
git cat-file -e 9a5c5e4:runtime/objc
git cat-file -e 9a5c5e4:research/userland-choice
```

A minimal R01 consumer is `#import <objc/runtime.h>` followed on the next
line by `Class probe(void) { return objc_getClass("NSString"); }`.
It compiles with the probe headers and leaves `_objc_getClass` undefined.
R01 must provide the actual runtime. I04 is provisional at PR #191.
No framework linked, no guest or reference run, no T0 verdict. Upstream
fallbacks such as AppKit/NSStubForwarding.m cannot stand in for Tirol's
required T0 UNSUPPORTED trap. Audit and replace them before guest grading.

For the AppKit input, run the following from the repo root with SRC set
to the scratch directory's src subdirectory. Expect I01 rejection including
APPLE_MEDIA on disclosure, ruler and toolbar images. Only code and headers
enter the measurement. Exclude media and review per-file grants before import.

```sh
python3 policy/imports/imports.py --json scan "$SRC/darling-cocotron/AppKit"
```
