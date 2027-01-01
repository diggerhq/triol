# N01-2-2-1-1 · UIFoundation CFData dependency

Claimed against #357 and #343. Host compilation and runtime export measurements only.

## First divergence

Compile this one-line Objective-C input with the #357 search path.

    #import <AppKit/AppKitIvarLayout.h>

The include chain through QuartzCore/LegacyIvarLayout.h reaches
Foundation/NSLegacyIvarAccess.h:30 and fails on CoreFoundation/CFData.h.
With the scanned headers, line 62 fails on the undeclared
`objc_getAssociatedObject`. Withdrawing only CFData.h restores the original
error. A synthetic SDK-only banner added to a copy of the real header
triggers I01 APPLE_NON_OPEN_TERMS.

**0 of 41 pairs compile.** [report.json](report.json) expands each of the
seven translation unit results across its #357 app IDs. The separate
NSTextStorage cohort is excluded. #343 stops on any non-header error, so
this check reuses its staging and compiler flags and captures the first
diagnostic directly. No apps ran.

## Associated objects

The seven sources and staged include trees contain four direct calls,
all in Foundation/NSLegacyIvarAccess.h. Lines 62, 65 and 80 get storage.
Line 69 sets it with OBJC_ASSOCIATION_RETAIN_NONATOMIC. Both functions
are exported by GNUstep libobjc2 v2.2.1 (MIT, ELF dynamic symbols) and
R01 (arm64 Mach-O exports from its build script). Neither is exported by
GCC libobjc4, the host library selected by GCC. No runtime was replaced.
These checks establish symbol availability only. CF linking, ABI
compatibility and retention semantics remain untested.

## Reproduce

Use Debian trixie amd64 with the three Triol commits available locally.
From the root of a clone with access to the PR refs, run

    git fetch origin refs/pull/357/head refs/pull/343/head 1a59ab4af7cd21aefbe66152e05b0999eb908bb0
    apt-get update
    apt-get install -y --no-install-recommends git ca-certificates python3 clang gcc g++ libgnustep-base-dev libgnustep-gui0.32 cmake ninja-build libffi-dev libblocksruntime-dev robin-map-dev llvm-19 lld-19 libc++-19-dev
    export PATH=/usr/lib/llvm-19/bin:$PATH
    python3 research/uifoundation-cfdata/check.py

Measured with clang 19.1.7, GNUstep Base 1.31.1, GUI 0.32.0 and libobjc4
14.2.0. For cached Git inputs add `--cache DIR` containing repos triol,
darling, cocotron, foundation, core and objc at the recorded revisions.
R01 still downloads its digest-checked build headers. Use `--record` only
to regenerate this ticket's report.

The check archives #357 and R01, loads #343 via #357 and verifies the
predecessor I01 scans. [core.json](core.json) selects four files under
Sources/CoreFoundation/include from swift-corelibs-foundation 6.0.3.
The scratch import maps them into CoreFoundation/ beside the root LICENSE.
I01 identifies Apache-2.0. The report also records the Swift Runtime
Library Exception, commit and SHA-256 per file. Upstream headers, runtimes
and build outputs stay in scratch.
