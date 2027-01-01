# Ghostty for macOS 1.4.0

This host probe reproduces two independent refusals on the official ARM64
main executable. At d5c637bd, startup rejects the 22,031,024-byte slice
at the 16 MiB store limit. The planner reports weak definition coalescing
as unsupported. No launch files are produced.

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

Only the main image is supplied. The survey lists features from strict
inspection. The actual planner uses --aliases, so the survey list alone
does not predict the order of subsequent failures. The startup command
also selects --verify-signatures. Neither refusal establishes signature
acceptance, framework availability, guest execution or window rendering.

The main header has WEAK_DEFINES and BINDS_TO_WEAK set. Of 2,723 chained
import table entries, 17 use ordinal -3 (weak lookup). These are table
entries, independent of the number of bind sites. LLVM marks eight of
3,478 exports as weak definitions. The counts concern the main image only.

With the separate tstart change at 67e7e8f7, adding --large-store to the
same verified invocation reached weak_definition_coalescing (exit 1).
The default invocation retained the original store refusal.
