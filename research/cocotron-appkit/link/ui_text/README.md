# Localized Text runs

The Linux client uses a real Foundation Bundle with two string tables.
It tests positional integers, Unicode, missing and empty translations,
invalid specifiers, verbatim substrings, style precedence, inheritance
and independent environment snapshots. Concatenation keeps run boundaries.
Outer modifiers win. Passing nil restores inheritance. Tabular digits
remain a typography request, and truncation is an environment value.
The experiment does not shape glyphs or lay out lines.

## Reproduce on the host

From this directory use Linux Swift 6.4.2 and LLVM 21.1.8. Use the
same inputs and output directories as the gradient check (#713 e140d9b1).
FONT and COLOR point at link/ui_font (#711 3fe432a9) and link/ui_color
(#712 40ccccf0). Supply their check outputs, #708 base and #710 animation
outputs and the exact Swift sources from #707 and #709.

```sh
scratch=$(mktemp -d)
git show 2cd41b4d:research/cocotron-appkit/link/ui_localized/Key.swift > "$scratch/Key.swift"
python3 -IB check.py "$CACHE" "$RUNTIME" "$SDK" "$SRC" "$THIN" \
  "$scratch/Key.swift" "$VALUES" "$ENVIRONMENT" "$FONT" "$COLOR" \
  "$FONT_OUTPUT" "$BASE_OUTPUT" "$ANIMATION_OUTPUT" "$COLOR_OUTPUT" \
  "$GRADIENT_OUTPUT" "$scratch/out"
```

The installed Swift 6 ARM64 build adds nine key names (229 total) then
16 Text and environment names (245 of 654 strong imports). Each omission
must fail on precisely that group. The signed images have 224 and 235
strong bindings. The final image uses the real NSString and NSBundle
classes. We checked method symbols, including localizedStringForKey:value:table:.
The Darwin lookup path was linked only. Linux Foundation and imported
SDK headers emit library evolution and Clang import warnings.

## ABI boundary

The pinned caller at 0x100019668 takes the localized key in x0 through x3.
The storage helpers at 0x10001b1dc and 0x10001c154 select a Swift object
in x0 for tag 1 or the String bridge word in x1 otherwise. The modifier
array lives in x3. The client checks tag bytes and size. Text.ll checks
direct four-word results for both constructors and five modifiers.

The original resilient Font, Weight and Color inputs in this experiment
still give indirect modifier parameters where the caller passes direct
values. This image measures names and return conventions only. The View
witness and Foundation.AttributedString initializer remain absent.
No guest staging, rendering or application execution.

Original Apache-2.0 experiment and fixtures using public API shapes and
measurements from the pinned main. No SDK files or binaries included.
