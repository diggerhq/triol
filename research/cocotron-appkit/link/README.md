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
