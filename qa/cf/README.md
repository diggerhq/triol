# R03-1 CoreFoundation host vectors

Claimed by worker/R03-1 for [the brief](../../first-wave/next/R03-1.md).
Report in the worker PR. The coordinator owns the brief and queue.

R03 #253 at df9f05c082558e9276fcea33d299b2d5c9d71de4 provides
`frameworks/CoreFoundation/probe/cf_api.h` but no linkable Linux CF.
Keep Linux comparator results separate from Darling conformance.

## Reproduce on Linux x86-64

Use Python 3.10+, Git, a C11 compiler, GNU nm and a linker with
`--wrap`. Run from the repository root. The verifier reads Git objects
at the PR pin, fetching that commit if missing. Each run fetches Darling
into a temporary directory using R03's tree digest check.

```sh
qa/cf/check.py --imports
# With a Linux Swift installation
qa/cf/check.py --comparator "$(dirname "$(command -v swift)")/../lib/swift/linux/libFoundation.so"
# With the Nix swiftPackages.swift-corelibs-foundation package
qa/cf/check.py --comparator /nix/store/*swift-corelibs-foundation-6.4.2-dev/lib/swift/linux/libFoundation.so
# Once a Linux build of R03 exists
qa/cf/check.py --library /absolute/path/to/libCoreFoundation.so
```

All modes compile against R03's probe declarations, extract CF imports from
the ELF object and check them against `imports.json` and R03's lexical
definition scanner on Darling d11dc471. This catches missing definitions
but cannot establish linkage or behavior. Runtime modes print the supplied
library's SHA-256. The caller supplies its provenance. The tested Nix
Swift Foundation 6.4.2 differs from R03's source comparator pin (6.2.4).

## Expectations and sources

Original Apache-2.0 tests derived from the public
[Core Foundation API](https://developer.apple.com/documentation/corefoundation)
and the public declarations and comments in
[swift-corelibs CF headers](https://github.com/swiftlang/swift-corelibs-foundation/tree/swift-6.2.4-RELEASE/Sources/CoreFoundation/include).
No SDK, upstream code or binaries are included. The external Darling
source and Swift comparator retain their own licenses (see R03's
`upstream/darling.json` and `upstream/swift-corelibs.json` for source pins).

- CFString.h gives UTF-16 lengths in code units. The rocket occupies two.
  `compare.tsv` columns are name, UTF-8 left, right, decimal flags, expected
  signed comparison. Flags 1, 64 and 128 fold case, compare digit runs
  numerically and ignore diacritics respectively. The link wrapper clears
  bit 64. Only exit 1 with the exact reversed numeric result counts as rejection.
- CFNumber.h permits different internal storage. Check exact signed widening
  and mixed comparisons, without asserting the stored type.
- CFDate.h defines zero as 2001-01-01 UTC, 978307200 seconds after Unix zero.
- CFDictionary.h and CFSet.h define key equality, hash and ownership callbacks.
  Distinct stack addresses compare equal by content. All keys collide.
- CFPropertyList.h defines XML v1 and binary v1. Check wire prefixes, detected
  format and structural equality, allowing arbitrary dictionary ordering.
