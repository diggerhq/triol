# SwiftUI Transaction and Binding replay

Host-only alternative to #718. The #716 Animation source already freezes
Animation. This checker also freezes Transaction and makes its nested Storage
class usable from inline code. Only the scratch copy changes. The checker
rebuilds eleven sources as one module with #719 BindingState.swift. It never
links the old BindingState.o, Direct.o, View.o or Structure.o. Rebuild clients
too, because withTransaction now takes the reference directly.

Use the Linux Swift 6.4.2 and LLVM 21.1.8 setup from #718. Supply #711 numeric,
#708 base, #716 direct and #718 structure outputs, #714 Key.swift (2cd41b4d)
and the original ARM64 Ghostty slice. From research/cocotron-appkit:

```sh
scratch=$(mktemp -d)
python3 -IB link/ui_transaction/check.py "$CACHE" "$RUNTIME" "$SDK" "$SRC" \
  "$THIN" "$KEY" "$FONT_OUTPUT" "$BASE_OUTPUT" "$DIRECT_OUTPUT" \
  "$STRUCTURE_OUTPUT" "$scratch/out" \
  --font "$FONT_DIR" --color "$COLOR_DIR" --gradient "$GRADIENT_DIR" \
  --text "$TEXT_DIR" --view "$VIEW_DIR" --structure "$STRUCTURE_DIR" \
  --binding "$BINDING_DIR"
```

The optional directories default to sibling link/ui_* directories. For
split checkouts use those directories from #711, #712, #713, #715, #717,
#718 and #719 (dea0fbf7) respectively. pins.json checks source, object,
provider and export list hashes before compilation.

## Evidence and limits

The separate optimized ARM64 client in resilient/Layout.ll needs metadata
for Transaction and Binding sizes. Layout.ll after freezing returns constants
8 for Transaction, 16 for State of Bool, and 17 (stride 24), 24 and 32 for
Binding of Bool, Double and String respectively. Layout.o still uses x8 for
generic results. It reads two words followed by a byte or Double at +16,
or four words for the String case. Instruction checks pin this toolchain's
register allocation. Compare the original sites documented in #719.

Ghostty calls its Transaction copy helper at 0x1001023cc with one word
saved at fp-0x58. The helper at 0x100108268 loads TransactionVN and calls
the copy witness at +0x10 via the table at metadata[-1]. The export remains.
These observations do not establish graph layout or runtime compatibility.

Nine separate Linux clients passed. Removing libswift_Concurrency failed
on exactly the five task-local imports. The linker-signed ARM64 image
has all 14 Binding and State names among 273 of 654 strong names, 258
positive strong imports, 313 bind sites and 863 rebases. Observed SHA-256
`065f22a6c678b8c390da1d679667444b81ee8461dd85d15df8d4d239316a3b6e`.

Original Apache-2.0 experiment using the sibling sources and measured
caller behavior. No binaries distributed, guest staging or app execution.
