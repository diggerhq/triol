# ARM64 AppKit export check for Ghostty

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

Two builds produced identical results with the versions above.

| Image | SHA-256 | Direct exports | Unresolved flat imports |
|---|---|---:|---:|
| AppKit | `7b8d0ca00c8d5fdad85d3cf16159b7b86d7ddb35a116a88267296b50fadd642c` | 5444 | 1061 |
| UIFoundation | `4b9bd191b5d73dea231759971cd01b550af06bc005485a37295d4d9b3e41fb03` | 97 | 6 |

The checker compares Ghostty's chained imports at ordinal 8 to direct trie
exports and the actual re-export command. AppKit supplies 84 required names.
UIFoundation supplies `_NSFontAttributeName` and `_NSForegroundColorAttributeName`.
All six weak names are absent. For example, the exported
`_NSAccessibilityPostNotification` still needs the unresolved
`_NSAccessibilityPostNotificationWithUserInfo`. See each image's `.flat`
file for the complete missing list and `.errors` for strict linker diagnostics.

The normal NSApplication object and the AppKit image must both import
`___NSInitializeProcess` (C name `__NSInitializeProcess`). Neither image
defines it. A separate, unlinked control compiles NSApplication with
`-DDARLING` and no shim, which omits the call. Pinned darling-foundation
defines a constructor in `src/NSProcessInfo.m` under DARLING. Verify the
actual Foundation constructor runs once before selecting that variant.
