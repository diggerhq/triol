# Structural SwiftUI views

This extends the host graph experiment in #717. Apple's graph layout is
unknown. The types and dispatch here operate on local snapshots only.
No guest staging, rendering or application execution.

## Behavior

- AnyView holds a single Swift reference and opens the stored existential
  for single and list dispatch. Re-erasure shares the box. The type alone
  cannot determine how many list items the value contributes.
- EmptyView yields an empty group and zero list items. Group stores its
  builder result and uses the existing Body traversal.
- _ConditionalContent constructs only the selected branch. A static count
  is available when both branches have the same known count.
- TupleView requires a tuple of views. Single dispatch preserves grouping.
  List dispatch flattens the children in declaration order. Mirror supplies
  values and Swift's Reflection SPI supplies field types for counting
  without reading bodies. An unknown child count or overflow produces nil.

The separate Linux Swift client checks selected branch construction,
body reads, styled text, scheme resolution, heterogeneous labeled tuples,
empty and nested groups, erasure and static versus dynamic counts. A
scratch mutation reversing tuple list order failed the first run check.
The strict link must lose precisely 15 names when Structure.o is omitted.

## Run

Use the #717 inputs with Linux Swift 6.4.2 and LLVM 21.1.8. Supply the
#711 numeric output, #708 base, #716 direct build and #717 view output.
Key.swift comes from #714 2cd41b4d, Values.swift from #707 and
Environment.swift from #709. From research/cocotron-appkit:

```sh
scratch=$(mktemp -d)
python3 -IB link/ui_structure/check.py "$CACHE" "$RUNTIME" "$SDK" "$SRC" "$THIN" \
  "$KEY" "$VALUES" "$ENVIRONMENT" "$FONT_OUTPUT" "$BASE_OUTPUT" \
  "$DIRECT_OUTPUT" "$VIEW_OUTPUT" "$scratch/out"
```

For separate checkouts, append --view, --text, --color and --font with
the respective link/ui_* directories. The checker verifies the source,
object and provider hashes recorded by #717. It uses the frozen Font
and Color copies from #716.

## ARM64 evidence

The pinned caller at 0x100152bd0 consumes AnyView in x0. At 0x10007ce3c
it passes a result pointer in x8 to the generic TupleView initializer.
Layout.swift compiles separately against the emitted SwiftUI module.
Layout.ll checks those conventions and these concrete sizes in bytes:

| Type | Size |
| --- | ---: |
| EmptyView | 0 |
| AnyView | 8 |
| Group&lt;Text&gt; | 32 |
| TupleView&lt;(Text, Color)&gt; | 40 |
| _ConditionalContent&lt;Text, Color&gt; | 33 (stride 40) |
| _ConditionalContent&lt;EmptyView, EmptyView&gt; | 1 |

These are compiler measurements of this implementation. The check does
not establish Apple's enum tag ordering or the layout of its erasure box.
Reflection ran on Linux. ARM64 reflection was linked only.

The signed image has 273 of 654 strong names, 258 strong imports,
316 bind sites and 874 rebases. All 20 added imports resolve to Swift Core.
Inspect additional, exports, remaining, inputs.json and trace.json.
Observed SHA-256
`286a8624c2d0d6279722fceab7d424b1395430a810352be7c59dd0fa0e48b644`.

Original Apache-2.0 work using public Swift API shapes and measured names
and call sites in the pinned Ghostty main. No SDK or binary included.
