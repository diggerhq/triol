# Ghostty for macOS 1.4.0

The unchanged ARM64 main stops at its first dependency,
`/usr/lib/libc++.1.dylib`, with the aliases planner and with verified
large-store startup including the bundled Sparkle framework. The default
16 MiB store still rejects the 22,031,024-byte executable. Neither startup
mode writes launch files. These observations were reproduced
on main at 4e2c6265.

## Reproduce

From the repository root, with Python 3, Cargo, 7-Zip with DMG support,
llvm-objdump (tested with 19.1.7) and curl for initial acquisition, run

```sh
integration/ghostty/check.sh --download
integration/ghostty/check.sh
```

The second invocation uses only the cached DMG. Set TIROL_V2_CACHE to
choose a cache outside the checkout. The probe uses the existing
[corpus](../../research/v2-targets/corpus.json) pin, verifies the DMG and
the exact byte range selected from Ghostty.app/Contents/MacOS/ghostty,
and removes temporary files on exit. It neither signs nor executes the app.

Exit zero means the observations in baseline.json were reproduced.
The JSON report goes to stdout. A different result, including progress,
requires inspection and exits nonzero. The control plans an original
A12 chained-fixup executable with its library and checks that omitting the
library produces missing_dylib.

## Scope

The planner and default startup get only the executable. The second
startup uses --large-store with --verify-signatures and the original
ARM64 Sparkle image from the same pinned DMG. The executable requests
libc++ before Sparkle, so this test alone cannot establish run-path lookup.

A separate generated executable uses the original two run paths and just
the Sparkle dependency. Without the framework it fails on the @rpath name.
Adding the bundled framework moves the failure into Sparkle, which asks for
`/usr/lib/libcompression.dylib`. This isolates lookup from the rest of
Ghostty. Neither case demonstrates symbol binding, signature acceptance,
initializer execution or rendering. The strict survey remains independent
of the aliases profile.

The main header has WEAK_DEFINES and BINDS_TO_WEAK set. Of 2,723 chained
import table entries, 17 use ordinal -3 (weak lookup). These are table
entries, independent of the number of bind sites. LLVM marks eight of
3,478 exports as weak definitions. The counts concern the main image only.

## Optional local Darling replay

Use a thin ARM64 libc++ from a local open-source Darling build and its
previously recorded SHA-256. The [I02 build](../../research/darling-userland/README.md)
lists the output at src/external/libcxx/libc++.1.dylib. Keep it outside Git.
The wrapper changes to the repository root, so use an absolute file path.

```sh
integration/ghostty/check.sh --darling-libcxx "$LIBCXX_FILE" "$LIBCXX_SHA256"
```

This adds a separate result under `darling`. Both tools receive Ghostty,
Sparkle and the checked snapshot under /usr/lib/libc++.1.dylib. The observed
next missing dependency is Carbon. The walk stops before symbol binding.
The supplied hash checks file identity only. A generated test library can
also advance dependency lookup and cannot establish C++ compatibility.
The default invocation omits this result and needs no Darling files.

## AppIntents and Swift imports

Run `integration/ghostty/check.sh --swift-imports > /tmp/ghostty-swift.tsv`
with the pinned DMG cached. This reads the ARM64 main executable without
loading providers. The SHA-256 covers sorted tab-separated rows with LF
terminators, excluding the header. Each row gives the one-based library
ordinal, install name, load command kind, import strength and symbol.

The filter includes all AppIntents and libswift* imports plus names starting
with `_$s` from any direct dependency. It captures Swift runtime entry points
that lack Swift mangling. Only chained imports count here. The 19 additional
weak FORCE_LOAD names in the symbol table are excluded.

| Provider | Required | Weak |
| --- | ---: | ---: |
| AppIntents | 165 | 26 |
| Foundation (Swift names) | 236 | 2 |
| SwiftUI | 654 | 62 |
| Other 15 libraries | 767 | 7 |
| Total | 1822 | 97 |

All 191 AppIntents names use Swift mangling. The framework has a required
load command even though 26 imports are weak. These counts measure demand
only. They do not establish which symbols a provider exports or executes.

## Offline bundle consistency

With the verified DMG cached as above, run `python3 -IB integration/ghostty/seal.py`
from the repository root. This separate diagnostic follows the pinned release's
explicit ARM64 inventory through Sparkle, its four helpers and DockTilePlugin.
It compares 1,424 SHA-256 code pages across seven images, the primary CodeDirectory
special slots, six nested code hashes and 939 files2 resource digests, including
optional localizations present in this release. A separate walk checks the six Sparkle
symlink targets and both PkgInfo files against this release's observed layout
and rejects unlisted regular files or special files. Those layout checks do
not establish a cryptographic seal. Empty directories are ignored.
Six in-memory controls cover changed executable, Info.plist, plugin asset
and PkgInfo bytes, a redirected alias and an extra file.

This measures internal consistency only. It does not evaluate CMS trust,
timestamps, designated requirements, entitlement policy, resource exclusion
rules or other architectures. It cannot authorize a launch or write launch files.
