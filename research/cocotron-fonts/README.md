# N01-2-3: FreeType-free font path for Cocotron's NSFont on arm64

N01-2 (PR #310) compiled 412 of 437 Darling Cocotron AppKit TUs for
`arm64-apple-macosx11`; five failed on `error: 'ft2build.h' file not found`
because they import Cocotron's `<Onyx2D/O2Font_freetype.h>`. This directory
gives them a FreeType-free path: an original backend interface, a header that
takes the place of Cocotron's, and a stub backend that reports UNSUPPORTED
and traps. With `include/` first on the include path and N01-2's profile and
shim otherwise unchanged (read-only at the pin), all five compile.

| File | What |
|---|---|
| `include/tirol/font_backend.h` | The backend interface: 9 C operations, no FreeType, fontconfig or ObjC types, for Q03's CoreText path to implement |
| `include/Onyx2D/O2Font_freetype.h` | Replaces Cocotron's header: only the 9 functions the 5 TUs call, as inline forwards to the interface |
| `include/fontconfig/fontconfig.h` | The 13 fontconfig calls, 5 types and 14 constants `DarlingDisplay.m` uses itself (it is a fontconfig client); a compile seam, not a fontconfig |
| `stub/font_backend_stub.c` | Defines all 22 functions; each writes `TIROL UNSUPPORTED font_<op>` to fd 2 and traps. No metric, no empty answer |
| `base/` | Byte copies of N01-2's `results/build-files.tsv`, `results/summary.json`, `subsystems.json` (sha256 in `pins.json`) so the recount runs offline |
| `tools/fetch.sh` | Fetches N01-2 at `a055d0f` and runs its own `tools/fetch.sh` (pinned upstream inputs) into scratch |
| `tools/measure.py` | Compiles the TUs N01-2 recorded as `ft2build.h`-blocked with N01-2's `command()`, plus `-I include` (or without, `--no-fonts`) |
| `tools/recount.py` | N01-2's table with those rows replaced, its per-subsystem counts and the delta |
| `tools/stubcheck.py` | Builds the stub with a host harness and calls every declared function in its own process |
| `tools/check.py` | `verify` (offline) and `full DIR` (see below) |
| `results/fonts-files.tsv` | The 5 TUs: status, classes, backend symbols left undefined, FreeType headers read (from `clang -MD`) |
| `results/build-files.tsv`, `results/summary.json` | N01-2's table and summary recomputed, with `delta_vs_n01_2` |

## What the font classes need from a backend

Measured by compiling each TU with an empty replacement header and reading the
undeclared-function errors, then `llvm-nm -u` of the objects:

| TU | Calls | Backend operation |
|---|---|---|
| `NSFont.m` | `O2FontIsEmojiStandIn` | `is_emoji_stand_in` |
| `NSFontDescriptor.m` | `O2FontHasFaceForName` | `has_face_for_name` |
| `NSFontFamily.m` | `O2FontCopyInstalledFaces`, `O2FontRegistryGeneration` | `copy_installed_faces`, `registry_generation` |
| `NSFontManager.m` | `O2FontCopyInstalledFamilyForStandardFamily`, `O2FontCopyStandardFamilyNamesWithStandIn` | `copy_standard_family`, `copy_standard_names` |
| `DarlingDisplay.m` | `O2FontSharedFontConfig`, `O2FontListFonts`, `O2FontMatchFont` + 13 `Fc*` calls | `shared_match_config`, `list_fonts`, `match_font` + `fc_*` |

None of the five uses the `O2Font_freetype` class, FreeType types or glyph
rasterisation. Metrics, glyphs and outlines go through Onyx2D's `O2Font`
(`<Onyx2D/O2Font.h>`, no FreeType), whose functions the objects leave
undefined as before (`O2FontCopyFaceName`, `O2FontSystemNameForFace`, ...).
Those are Onyx2D's, out of this ticket.

For Q03: the six NSFont-side operations take and return CoreFoundation objects
(arrays of face dictionaries, strings) and a `CGFontRef`, which is what
CTFontManager / CTFontDescriptor produce. The three `DarlingDisplay` ones are
fontconfig-shaped because that file calls fontconfig directly; a CoreText
backend should replace `DarlingDisplay`'s family listing rather than
implement fontconfig (proposed child below).

## Result

clang 21.1.8, `-target arm64-apple-macosx11`, N01-2's profile and shim at
`a055d0f`, E04 matrix sha256 `46eba7f4…b028c` (unchanged).

| | N01-2 | With this path | Delta |
|---|---|---|---|
| TUs compiled | 412 / 437 | 417 / 437 | +5 |
| Classes defined | 517 | 523 | +6 |
| E04 classes defined | 159 / 186 | 162 / 186 | +3 |
| E04 app-class cells defined | 1,303 / 1,505 | 1,344 / 1,505 | +41 |
| Text: TUs / E04 classes | 31 / 35, 9 / 27 | 35 / 35, 12 / 27 | +4, +3 |

Gained E04 classes: `NSFont` (25 apps), `NSFontManager` (13), `NSFontDescriptor` (3).
New classes defined also include `NSFontFamily`, `NSNibFontNameTranslator`,
`DarlingDisplay`. Text still misses 15 demanded classes (`NSParagraphStyle`,
`NSTextStorage`, `NSLayoutManager`, ...), which live in Darling's UIFoundation
(N01-2-2), not here.

A defined class is an exported `_OBJC_CLASS_$_<name>`, not behaviour: every
font-backend call traps until Q03 provides a backend.

## Check

```sh
./check.sh          # offline: unit tests, stub check, verify committed counts (python3, cc, nm)
./check.sh --full   # + fetch N01-2 and its inputs, positive, negative, cross-check, arm64 stub
```

`--full` needs git, clang 21 as `CC`, `llvm-nm` as `NM`, `CLANG_RESOURCE_DIR`
when builtin headers live apart (Nix). It checks:

- **base**: `base/*` byte-equal to the files at the N01-2 pin.
- **positive**: the 5 TUs rebuilt, thin arm64 `MH_OBJECT`s (N01-2's `run()` checks the
  header), table byte-equal to `results/fonts-files.tsv`; no header read whose name
  mentions freetype or ft2build; `NSFont.o` defines `_OBJC_CLASS_$_NSFont`.
- **negative**: the same compile with N01-2's command unchanged (Cocotron's header
  again, so `<ft2build.h>`, and no interface header) gives N01-2's recorded
  `error: 'ft2build.h' file not found` for every TU.
- **cross-check**: N01-2's own `summarize.py` on the merged table equals `tools/recount.py`.
- **stub**: built for `arm64-apple-macosx11`, a thin `MH_OBJECT` defining every backend
  symbol the 5 objects leave undefined.

Offline, `tests/test_stub.py` `StubTraps.test_every_stub_traps` is the named test:
each declared function must die by SIGTRAP/SIGILL with exactly
`TIROL UNSUPPORTED font_<op>` on stderr. `test_metric_returning_stub_fails`
mutates each of the 22 functions in turn to return a value (`12` for numbers and
booleans, `0` for pointers, a bare return for void) and requires the check to
reject exactly that function. `tests/test_check.py` rejects edited counts,
a failed TU, a FreeType header read and an undeclared backend symbol.

## Stubs

- **Font backend**: `stub/font_backend_stub.c`, all 22 functions trap UNSUPPORTED. Real
  answers come from Q03 (#263, not consumed here).
- **fontconfig**: `include/fontconfig/fontconfig.h` declares the subset `DarlingDisplay.m`
  uses; the stub defines those functions, trapping. No fontconfig is fetched or linked.
- **N01-2** (PR #310) not merged: pinned at `a055d0f`, read-only; `base/` copies three files.
- **R01**, **SDK**: as in N01-2, public objc4-951.7 headers and Darling's open header tree.
- Nothing is linked or run on the target; the stub is run only on the host.

## Proposed children

- **N01-2-3-1** (Q03 side, `frameworks/CoreText` owner): implement the six NSFont-side
  operations of `include/tirol/font_backend.h` over CoreText; needs Q03.
- **N01-2-3-2** (U01 / AppKit owner): replace `DarlingDisplay`'s fontconfig family listing
  (`allFontFamilyNames`, `fontFamilyNameForGenericFamily:`, typeface listing) with the
  backend's `copy_installed_faces`, then drop `include/fontconfig/` and the three
  fontconfig-shaped operations.
- **Onyx2D `O2Font`**: the objects leave Onyx2D core `O2Font*` functions and
  `_OBJC_CLASS_$_O2Font` undefined; whoever owns the CoreGraphics font path needs them.
