# ARM64 AppKit export check for Ghostty

Follow the [combined AppKit relink](appkit.md) and [Swift overlay](overlay/README.md)
to check Ghostty’s separate framework and Swift dependencies.
See the [HIToolbox experiment](hitoolbox.md) for event dispatch and queue checks.

Research only. Both strict links fail. The subsequent diagnostic links use
`-undefined dynamic_lookup` to inspect exports despite missing dependencies.
Keep these images out of the guest store. No API behaviour, process startup
or GUI has been tested. The original compile measurement stays unchanged.

Run from `research/cocotron-appkit` with Python 3, Git, Clang, ld64.lld and
LLVM tools 21.1.8. Use the directories containing `fontconfig/fontconfig.h`
(Fontconfig 2.18.4) and `ft2build.h` (FreeType 2.15.0). These are compile
headers only. CoreSVG comes from the pinned Darling tree. Use the verified
Ghostty archive cache from `../../integration/ghostty/check.sh --download`
or append `--thin /path/to/ghostty-arm64` for an already extracted slice.
Both routes check the same SHA-256.

```sh
scratch=$(mktemp -d)
sh tools/fetch.sh "$scratch/src"
python3 -IB link/check.py "$scratch/src" "$scratch/work" \
  "$FONTCONFIG_INCLUDE" "$FREETYPE_INCLUDE" --jobs 8
```

Use fresh scratch outside the checkout. Keep the mixed-license sources,
objects, images and extracted application there. Each build checks the
source revisions and needs a new work directory. The diagnostic uses the
412 successful units in the original table, omits five upstream stub,
forwarding and placeholder units listed in `EXCLUDE`, then adds four font
and three image units. UIFoundation contains just the pinned
`NSTextAttributeKeys.m`. AppKit re-exports it via LC_REEXPORT_DYLIB.

Two different absolute source and work roots produced identical images with
the versions above. Both compile paths map the resolved source prefix to
`/tirol-src` so file names in diagnostics are independent of scratch paths.

| Image | SHA-256 | Direct exports | Unresolved flat imports |
|---|---|---:|---:|
| AppKit | `5a6cfeb3eb7e02ba9635fb527324789a5dae14388261457b6dc1b7d6dd3f59d8` | 5444 | 1060 |
| UIFoundation | `4b9bd191b5d73dea231759971cd01b550af06bc005485a37295d4d9b3e41fb03` | 97 | 6 |

The checker compares Ghostty's chained imports at ordinal 8 to direct trie
exports and the actual re-export command. AppKit supplies 84 required names.
UIFoundation supplies `_NSFontAttributeName` and `_NSForegroundColorAttributeName`.
All six weak names are absent. For example, the exported
`_NSAccessibilityPostNotification` still needs the unresolved
`_NSAccessibilityPostNotificationWithUserInfo`. See each image's `.flat`
file for the complete missing list and `.errors` for strict linker diagnostics.

The original NSApplication object must import `___NSInitializeProcess`
(C name `__NSInitializeProcess`) as a control. The link uses NSApplication
rebuilt with `-DDARLING` and no shim. Neither image may import or define the
hook. Foundation build `463a5f7c` already registers it as constructor four
of five (slot 0x1aa360, target 0xc7b64). The routine handles logging.
NSProcessInfo reads arguments via `_NSGetArgc` and `_NSGetArgv`. A strict
build still needs a real Foundation dependency and guest verification of
constructor execution.

## Strict text dependency experiment

Run `link/strict.py` independently of the AppKit diagnostic. It builds a
CoreText constants library and nine UIFoundation units including the two
text keys required by Ghostty. This is a partial implementation. For example,
the upstream text block drawing and non-keyed paragraph encoding paths
still contain unimplemented methods. The check measures linking only.

Use the same pinned source tree and LLVM tools as above. Stage a scratch
root from [I02](../../darling-userland/README.md) ARM64 libraries. Set
`external` to the absolute build path ending in `src/external` and
`system` to the absolute directory containing the staged ARM64 libSystem
re-exports at their `/usr/lib/system` names. Use the same source-built
stack throughout. No Apple SDK or AppKit diagnostic image is needed.

```sh
sdk="$scratch/sdk"
fw="$sdk/System/Library/Frameworks"
mkdir -p "$sdk/usr/lib" "$fw/Foundation.framework/Versions/C" \
  "$fw/CoreFoundation.framework/Versions/A"
ln -s "$external/objc4/runtime/libobjc.A.dylib" "$sdk/usr/lib/libobjc.A.dylib"
ln -s "$external/libsystem/libSystem.B.dylib" "$sdk/usr/lib/libSystem.B.dylib"
ln -s "$system" "$sdk/usr/lib/system"
ln -s "$external/foundation/Foundation_arm64" "$fw/Foundation.framework/Versions/C/Foundation"
ln -s "$external/corefoundation/CoreFoundation_arm64" "$fw/CoreFoundation.framework/Versions/A/CoreFoundation"
python3 -IB link/strict.py "$scratch/src" "$scratch/text" "$sdk"
```

Use a fresh output directory. The linker needs CoreFoundation under its
install name to follow Foundation's re-export. The script disables default
search paths, requires strict resolution, checks both install names and
decodes chained imports. CoreText must bind its constant string class to
CoreFoundation. UIFoundation must export both text keys and bind the tracking
key to CoreText. No weak imports or special ordinals are accepted. Run
`sh check.sh` for offline rejection controls.

The measured provider SHA-256 prefixes are `463a5f7c` (Foundation),
`d16cf949` (CoreFoundation), `86d1d523` (libobjc) and `07ec9871` (libSystem).
The linker warns about dependencies targeting newer macOS versions, including
kernel 14 and dyld 26.4. A successful link does not establish deployment
compatibility or guest execution. Keep all build products outside Git.

See [CoreText font and shaping coverage](fonts.md) for the expanded host diagnostic.

[Check Onyx2D bindings](onyx.md) after building both graphics and text diagnostics.

[Font engines](engines.md) checks HarfBuzz and FreeType bindings in the Onyx2D and CoreText diagnostics.

[Fontconfig bindings for Onyx2D](fontconfig.md) extend the FreeType experiment.

[Native image codec check](jpeg.md) checks the ARM64 JPEG, PNG, GIF and zlib bindings.
