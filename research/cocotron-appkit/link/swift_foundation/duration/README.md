# Command duration in Ghostty notifications

Append this source to the existing #857 Foundation build. No extra library,
Clang module, Date or Locale source is required. Use the same absolute
paths, L15 toolchain and fresh output directory as the parent recipe.

```bash
base=$PWD/research/cocotron-appkit/link/swift_foundation
python3 -IB "$base/build.py" "$CACHE" "$RUNTIME" "$T/build" "$SRC" "$OUT" \
    --clang "$CLANG" --thin "$THIN" --source "$base/duration/DurationUnits.swift"
```

Keep any other --source, --locale and --data arguments in that invocation.
The new file supplies the top-level FormatStyle protocol for this subset.
A Date.FormatStyle nested inside Date is independent.

Run the standalone checks with Linux Swift 6.4.2, LLVM 21 and the pinned
arm64 main slice from integration/ghostty. Append `--image "$OUT/Foundation"`
to check the direct exports in a combined SDK link.

```bash
python3 -IB "$base/duration/check.py" --thin "$THIN"
```

## Import and ABI evidence

Ghostty 1.4.0 commit 83fb95624b0439ee660c2679b43b38c8b63769cd,
macos/Sources/Ghostty/Ghostty.App.swift lines 1693–1699 uses a Duration
in the command-finish notification. The pinned executable imports 18
strong Swift symbols from Foundation ordinal 4 at chained slots 409
and 622–638. The Objective-C NSUnitDuration import at 2683 is separate.

- At 0x1001328b8, units returns indirectly via x8. The Set occupies x0,
  width x1, nil maximumUnitCount x2/w3, zero strategy x4, nil valueLength
  x5/w6 and fractional strategy x7.
- At 0x100132930, formatted takes a style address, two Duration words,
  style metadata and a conformance witness in x0 through x4. The caller
  reads the two-word String through the indirect result buffer.
- Keep the nested types resilient. The client uses their metadata,
  value witnesses and the Unit Hashable and Equatable conformances.

The check compares the matrix with the pinned chained imports, tests
separate clients of a resilient module containing #857 localization,
and checks public symbols and IR calling conventions in an ARM64 diagnostic
object. The Linux Foundation reference uses explicit en_US. The diagnostic
object is compiled against a retargeted open Swift interface and is never
installed. Linux core export coverage does not establish Darwin runtime
coverage.

## Scope

US English abbreviated hours, minutes, seconds and milliseconds only.
The formatter omits zero units, rounds to nearest with ties to even using
integer components, and emits a single zero in the smallest allowed unit.
It supports positive field limits and minimum digit padding up to 64.
An empty unit set returns an empty string. Ghostty passes all four units
and no limits. No automatic locale selection, other widths, fractional
display, parsing, coding or arbitrary third-party FormatStyle witness
compatibility is claimed. The reference is Linux Swift Foundation.
A macOS comparison, real SDK link and guest notification remain separate.

Original Apache-2.0 code. Sources of interface facts are the pinned MIT
Ghostty call, research/v2-demand/matrix.tsv, public Swift Duration and
Foundation formatting declarations, and the Linux reference observations.
No SDK source or third-party binaries included.
