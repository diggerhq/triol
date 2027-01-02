# CPU transitions

On #882, Ghostty's SwiftUI ordinal 22 has five strong transition references
absent from the existing sources and exports. See imports.txt. The observed
caller is the pinned Ghostty 1.4.0 ARM64 slice (SHA-256 prefix 45580c2b).

- At 0x1000d5a9c opacity returns in x0. Scale at 0x1000d5ac4 takes 0.95
  and the center anchor in d0, d1 and d2. Combined at 0x1000d5ad0 receives
  scale in x0 and opacity in x1. The caller releases both operands.
- At 0x1000fbd3c move takes 2 or 0 in w0. The result is saved across
  opacity, then passed in x1 to combined at 0x1000fbd50.
- The frozen value holds one immutable reference. TransitionTraitKey
  uses the existing _ViewTraitKey and _TraitWritingModifier mechanism.

## Standalone Linux check

Use Swift 6.4.2, clang, GNU nm, patch and the environment from ui_stroke
(UI_PAINT from 80898dc0, FREETYPE_INCLUDE and FREETYPE_LIB). THIN is the
verified ARM64 slice. COLOR is ui_color/Color.swift from 40ccccf0.
NUMERIC is ui_font's output containing linux/libCoreGraphics.so and its
Swift module. From research/cocotron-appkit run

```sh
python3 -IB link/ui_transition/check.py "$THIN" "$COLOR" "$NUMERIC/linux"
```

The checker patches temporary source copies, builds SwiftUI with library
evolution, compares the optimized separate client's imports with Ghostty,
checks direct returns and argument types in Swift IR, links the client
and runs five suites. The transition suite compares full padded RGBA
planes, verifies modifier order, group opacity, list children, identity
and invalid input. This checks Linux behavior and pinned ARM64 caller
evidence. The shared Darwin link and guest execution remain separate.

## Shared build integration

Include Transition.swift after the effects layer. Apply layout.patch to
the prepared Layout.swift after ui_effects/layout.patch and render.patch
to the prepared render/Image.swift after ui_effects/render.patch with
zero fuzz. Compile Host.swift separately for the Linux tests. Include
TransitionDemand.swift in the optimized client. Add imports.txt to the
measured group. The Linux client also needs these three support names
outside that group.

```
_$s7SwiftUI13AnyTransitionVMn
_$s7SwiftUI18TransitionTraitKeyVAA05_ViewdE0AAWP
_$s7SwiftUI18TransitionTraitKeyVMa
```

A host supplies EnvironmentValues.transitionVisibility through the Tirol
SPI. Increase from 0 to 1 for insertion and decrease for removal. The
default 1 leaves the view unchanged. Finite inputs clamp to this range.
Steps interpolate independently and compose in declaration order. A move
uses the original width or height in a left-to-right layout. The existing
offscreen painter samples the combined inverse transform once using
nearest pixels and applies opacity to the flattened layer. Layout, hit
testing and accessibility retain their original geometry. There is no
clock, automatic view lifetime tracking or scheduling in this layer.

Original implementation based on the repository's CPU effects, items and
layout sources and public SwiftUI API shapes. No system SwiftUI or app
code is included.
