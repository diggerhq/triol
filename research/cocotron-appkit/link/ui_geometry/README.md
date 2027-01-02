# Geometry and preference replay

This host experiment extends the gesture replay with 19 strong and two weak
names from Ghostty's SwiftUI ordinal 22. The restricted linker-signed image
exports 407/654 strong names and four weak names, leaving 247 strong names
unresolved. The strict link has 291 positive nonweak imports across ten
providers, 378 binds and 1,765 rebases.

Use the installed Swift 6.4.2 and LLVM 21.1.8 setup from ui_gesture and GNU
patch. From research/cocotron-appkit, pass the gesture output as the last
input and a fresh output path.

```sh
scratch=$(mktemp -d)
python3 -IB link/ui_geometry/check.py "$CACHE" "$RUNTIME" "$SRC" "$SDK" \
  "$THIN" "$FONT_OUTPUT" "$BASE_OUTPUT" "$DIRECT_OUTPUT" "$TRANSACTION_OUTPUT" \
  "$OBSERVATION_OUTPUT" "$COMBINE" "$COLOR_DIR" "$HOST_DIR" "$GESTURE_OUTPUT" \
  "$scratch/out"
```

The replay verifies the prior export list and generated layout source before
applying layout.patch in scratch. It checks the independent ARM64 client's
undefined references for all 21 names and links the client with the full
object for SPI access. The pinned split view stores x0/x1 after 0x10007b6f8.
The frozen reader returns the closure pair unchanged. The command palette
reads d0/d1 after 0x1000537d0 and 0x1000537d8. GeometryProxy uses the
imported CGSize. The checker compares the generated getters and checks the
PreferenceKey descriptor order against the six strong pointers beginning
at 0x100f3ee10. The final equality requirement and constrained default are
weak imports.

The Linux client reuses a graph across proposals. The reader uses the
offered size, substitutes 10 on unspecified axes and places its child at
the origin. Preferences flow up with layout results. A writer replaces
the subtree value for its key. Sibling reduction starts at the first
contribution and skips absent keys. A decimal reducer with default 9
distinguishes 123 from accidental seeding or reversed traversal.

PreferenceHost commits only successful fits. Observers use key identity,
stack positions and nesting within a host. They compare with the default
on first appearance, forget removed observers and suppress equal updates.
Tests cover two keys of the same value type, independent siblings, removal,
reappearance, changed callbacks and failed layouts. Gesture, button and
layout controls rerun.

This model has positional identity only. It does not implement keyed
reconciliation, removed-view animation or platform host preference access.
Private graph ABI remains unknown. No diagnostic SDK or app goes into the
guest. Original Apache-2.0 code based on public shapes, pinned imports and
local compiler observations.
