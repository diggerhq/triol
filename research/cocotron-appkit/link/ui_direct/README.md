# Direct ARM64 SwiftUI values

The pinned Ghostty main uses direct x0 returns at Font.body (0x10004aa38),
Animation.linear (0x10006fe5c) and Color.red (0x1000e4d44). The historical
library-evolution builds return those values indirectly. Likewise,
Text.font and Text.foregroundColor take their optional reference in x0.
At 0x10004aae0 Text.fontWeight takes the bits of a Double in x0 and the
optional tag in w1, then four Text words.

This opt-in build freezes those three one-reference structs and the
single-Double Font.Weight in scratch. The original source hashes are
required. Private implementation classes become usable from inline code
so the compiler can serialize their reference layout. No original sources,
objects, manifests or installed providers change. All Swift consumers of
these values are recompiled together. Do not mix objects across layouts.

## Run from research/cocotron-appkit

Use the same Linux Swift 6.4.2 and LLVM 21.1.8 setup as #715. Supply the
#714 Key.swift (2cd41b4d), #707 Values.swift, #709 Environment.swift,
#711 numeric output, #708 base output and #715 check output. The last
argument is a fresh directory. Component source directories default to
link/ui_animation, ui_font, ui_color, ui_gradient and ui_text. Override
them with the corresponding options if the PRs are in separate trees.

```sh
scratch=$(mktemp -d)
python3 -IB link/ui_direct/check.py "$CACHE" "$RUNTIME" "$SDK" "$SRC" "$THIN" \
  "$KEY" "$VALUES" "$ENVIRONMENT" "$FONT_OUTPUT" "$BASE_OUTPUT" "$TEXT_OUTPUT" \
  "$scratch/out" --animation "$ANIMATION" --font "$FONT" --color "$COLOR" \
  --gradient "$GRADIENT" --text "$TEXT"
```

Tested sources are #710 5d04d1de, #711 3fe432a9, #712 40ccccf0,
#713 e140d9b1 and #715 05c17276. All five Linux clients ran against
one library. Compare before.ll and after.ll for the ARM64 constructor
and modifier signatures. The checker requires the original indirect
forms as a negative control and checks direct results and optional
arguments in the rebuilt module.

Two builds produced SHA-256
`466def3123ec30791a9e43f3d70c17801481b8c753978f9bd7523764db932aaa`.
The strict image retains the same 245 strong names. Of 236 strong imports,
only Swift Core's swift_setDeallocating is new relative to #715. There
are 279 bind sites and 678 rebases. See trace.json and inputs.json.

This checks selected ABI boundaries, without establishing full calling
convention or runtime compatibility. The image remains host-only. No
guest staging, app execution or rendering. Original Apache-2.0 tooling
using the existing Triol Swift sources and measured caller instructions.
