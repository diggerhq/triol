# N01-2: Darling's Cocotron AppKit core for arm64

Makes Darling's Cocotron AppKit (MIT, `darlinghq/darling-cocotron` at
`28b9a60`, the commit I02 pins) compile for `arm64-apple-macosx11` with one
original shim header, and counts what the objects define per subsystem
against E04's AppKit class demand. N01 takes the counts and the shim list
into its decision record; U01 takes the shim as its starting point.

Nothing upstream is committed: `tools/fetch.sh` fetches the pinned inputs into
scratch and fails on any pin mismatch.

| File | What |
|---|---|
| `shim/tirol_appkit_shim.h` | Original process-init hook declarations (one today: `__NSInitializeProcess`) |
| `pins.json`, `profile.json` | Pins and compile profile, copied from N01 (PR #231, `worker/N01` `afc9315`) so the counts are comparable |
| `subsystems.json` | Class-name rules for the five subsystems (project choice; first match wins, rest is `other`) |
| `tools/measure.py` | Compiles every AppKit TU with the shim, writes the per-file table |
| `tools/summarize.py` | Per-subsystem counts from the table and `../v2-demand/matrix.tsv` |
| `tools/check.py` | `verify` / `positive` / `negative` / `rebuild` (see `check.sh`) |
| `results/build-files.tsv` | Per file: subsystem, status, first error, defined classes, undefined shim hooks |
| `results/summary.json` | Per-subsystem counts, missing demanded classes, shim hooks and their users |

## Result

clang 21.1.8, `-target arm64-apple-macosx11`, public objc4-951.7 headers as the
R01 stand-in, Darling's open header tree, N01's flags plus `-include` of the shim.
E04 matrix sha256 `46eba7f4…b028c`.

| Subsystem | TUs compiled | Classes defined | E04 classes defined | E04 app-class cells defined |
|---|---|---|---|---|
| Application and event loop | 28 / 28 | 36 | 17 / 17 | 160 / 160 |
| Windows and views | 64 / 64 | 85 | 34 / 34 | 377 / 377 |
| Controls | 66 / 66 | 80 | 48 / 49 | 290 / 292 |
| Text | 31 / 35 | 24 | 9 / 27 | 40 / 181 |
| Menus | 14 / 16 | 16 | 6 / 6 | 72 / 72 |
| Other | 209 / 228 | 276 | 45 / 53 | 364 / 423 |
| **Total** | **412 / 437** | **517** | **159 / 186** | **1,303 / 1,505** |

N01 measured 411 / 437 on the same profile without the shim; the difference is
`NSApplication.m`. A defined class means a compiled object exports
`_OBJC_CLASS_$_<name>`; it does not prove behaviour, and some are upstream stubs.

- `NSApplication.m`, `NSWindow.m`, `NSView.m`, `NSEvent.m` compile to thin arm64
  objects; `NSApplication.o` defines `_OBJC_CLASS_$_NSApplication` and leaves
  `__NSInitializeProcess` undefined (U01 owns the definition).
- Without the shim line, `NSApplication.m` fails with
  `error: call to undeclared function '__NSInitializeProcess'` (clang's wording;
  the brief says "undeclared identifier").
- Text is the gap: `NSTextStorage`, `NSParagraphStyle`, `NSTextContainer`,
  `NSLayoutManager` and most other missing text classes live in Darling's
  `src/private-frameworks/UIFoundation` (main Darling repo), which AppKit
  re-exports, not in the Cocotron tree. `NSFont*.m` need FreeType headers.

The 25 failures, by cause:

| Cause | Files |
|---|---|
| Host backend headers: X11 5, Wayland 6, FreeType 5, D-Bus 3 | 19 |
| Private CoreSVG header (`NSImage.m`, `NSImageRep.m`, `NSSVGDocumentImageRep.m`) | 3 |
| `NSWindowWillOrderOnScreenNotification` declared only under `#ifdef DARLING` (`NSAccessibilityServer.m`) | 1 |
| `NIBDEBUG` undefined: clang predefines `IBOutlet` for Apple targets, so `NSNibLoading.h`'s `#ifndef IBOutlet` skips it (`NSNib.m`, `NSNibLoading.m`) | 2 |

Neither of the last two is a
process-init hook, so the shim does not cover them; see the proposed children.
Defining `DARLING` would also hide the `__NSInitializeProcess` call, but Tirol is
not Darling and that macro switches other Darling-only paths, so it is not used.

## Check

```sh
./check.sh          # offline: unit tests (edited counts rejected) + verify committed counts
./check.sh --full   # + fetch, positive, negative, full rebuild byte-equal to results/
```

`--full` needs git, clang 21 as `CC`, `llvm-nm` as `NM`, and
`CLANG_RESOURCE_DIR` when the builtin headers live apart from the compiler (Nix).
Regenerate the results:

```sh
sh tools/fetch.sh /tmp/n012/in
python3 -I tools/measure.py /tmp/n012/in /tmp/n012/work results/build-files.tsv
python3 -I tools/summarize.py results/build-files.tsv ../v2-demand/matrix.tsv results/summary.json
```

## Stubs

- **R01** (`runtime/objc`) not on main: public Apple objc4-951.7 headers stand in,
  fetched, not committed. Nothing is linked or run.
- **N01** (PR #231) not merged: its pins and compile profile are copied into
  `pins.json` / `profile.json`.
- **Ticket** defined in PR #302, not yet on main.

### Native Combine host link

Use the L15 cache and the complete output of
`runtime/swift/tools/concurrency.sh` from #684, including its sysroot and
resource links. Keep the original paths available. Supply the pinned Ghostty
1.4.0 ARM64 slice and a fresh scratch directory. Requires Git, tar, Python 3,
llvm-nm, llvm-objdump and ld64.lld on PATH.

```sh
git fetch origin bdc1b6e3827d999c88914bc587826aa93dfe487d
python3 -IB link/native_combine.py "$L15_CACHE" "$CONCURRENCY_OUT" "$THIN" /tmp/native-combine
```

The script compiles the U13 sources and helpers from scratch for ARM64
macOS 27 using the L15 compiler and installed Darwin Swift modules. It
checks that omitting concurrency fails on `_swift_task_alloc` and links
`/tmp/native-combine/Combine` with explicit libraries and chained fixups.
The JSON separates object references before linking from final image
imports. It checks the 92 required exports, provider order and export
coverage including libSystem reexports. The only special lookups are two
weak C++ definitions. The audit reads signature metadata. Cryptographic
verification, deployment compatibility and runtime behavior require
separate testing. Nothing is staged.

### Combine object diagnostic

From this directory, use the pinned Darling source tree from `tools/fetch.sh`
and the cached Ghostty 1.4.0 DMG from `integration/ghostty/check.sh --download`.
The optional `--thin PATH` takes the same SHA-checked ARM64 slice directly.
Fetch U13 once to make the pinned OpenCombine Sources tree available locally.

```sh
git fetch origin bdc1b6e3827d999c88914bc587826aa93dfe487d
python3 -IB link/combine.py --darling /tmp/n012/in/darling > /tmp/combine.json
```

Tested with Linux Swift 6.4.2, unwrapped Clang 21 and llvm-nm. The check
renames OpenCombine module references in scratch, adapts the Linux Swift
and concurrency interfaces for ARM64 macOS 15 and disables availability
checking and Objective-C interop. It builds the upstream C++ helpers with
Darling headers. The Swift object defines all 92 strong names at ordinal
11. Omitting the C++ object leaves ten helper references, which the check
requires it to resolve. The report lists 455 remaining external names
across the objects, including Swift concurrency and libc++ references.

These counts compare public names only. They establish neither ABI
compatibility nor runtime behavior. No framework is linked or staged.

### CoreServices umbrella

Run from this directory with the pinned Ghostty ARM64 slice and an ARM64
LaunchServices dylib. The output path must be new.

```sh
python3 -IB link/coreservices.py "$thin" "$launch_services" "$out/CoreServices"
```

This builds a linker-signed umbrella that reexports LaunchServices. The
pinned main has one strong import at ordinal 14, the default application
URL lookup for a content type. An ARM64 test client references its address
and links against CoreServices alone. With an ordinary load command in
place of the reexport, the client must fail to link.

The test checks the provider ID and direct export. It does not validate
the provider's dependencies or execute the lookup. A diagnostic provider
is suitable only for host inspection. Use the strict signed provider for
verified startup. Other CoreServices subframeworks are outside this test.
