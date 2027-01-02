# SwiftUI View dispatch experiment

**Apple's graph layout is unknown.** The graph value, inputs, outputs,
environment snapshots and depth budget here are local types. Do not
pass system graph memory to these methods or stage this image in a guest.
Matching symbols and descriptor ordering do not establish graph ABI,
actor isolation, rendering or application compatibility.

## Behavior

The default methods traverse Body through protocol witnesses. They
evaluate one body per level for single and list dispatch. Static count
queries traverse types without reading a body. A depth budget terminates
cycles and returns an explicit failure or unknown count. Text and Color
are leaves with Body == Never. Their witnesses use the existing styled
runs and color resolver. A missing RGB conversion or invalid translation
is a failure. A leaf contributes one list item regardless of run count.

The separately compiled Linux client passes nested values through an
existential and generic calls. Its pair groups single outputs and flattens
lists. Its line collection has a data-dependent count. The tests check
ordered dispatch, zero and unknown counts, body read counts, styled text,
appearance snapshots and failure propagation. Primitive body getters have
no value to return. Calling them directly violates the leaf contract.
Swift warns that the exhaustive switches over Never are unreachable.

## Run

From research/cocotron-appkit use the Linux Swift 6.4.2 and LLVM 21.1.8
inputs from #716 1c6cffae. Supply the #711 numeric build, #708 base
output and #716 direct output. The last supplies the exact frozen Color
and Font source copies and Direct.o. Use #714 Key.swift at 2cd41b4d,
#707 Values.swift and #709 Environment.swift. If the sources are in
separate trees, append --text, --color and --font pointing to their
respective link/ui_* directories (#715, #712 and #711).

```sh
scratch=$(mktemp -d)
python3 -IB link/ui_view/check.py "$CACHE" "$RUNTIME" "$SDK" "$SRC" "$THIN" \
  "$KEY" "$VALUES" "$ENVIRONMENT" "$FONT_OUTPUT" "$BASE_OUTPUT" \
  "$DIRECT_OUTPUT" "$scratch/out"
```

The strict ARM64 link reuses the prior objects and signed providers.
Omitting View.o must lose exactly 13 strong names. The resulting image
has 258 of 654 strong names, 238 strong imports, 288 bind sites and 786
rebases. The only new imports are the Never descriptor and
swift_getAssociatedConformanceWitness from Swift Core. Observed SHA-256
`1ab42912c1898549ada71cf931669c0f2b2165017d87c3c5d3391ee1a4dd810e`.

All 28 contiguous sets of requirement references in the pinned main,
including 0x100f35568 through 0x100f35590, match the linked descriptor.
The Body conformance and type precede _makeView, _makeViewList,
_viewListCount and the body getter. The checker follows the seven
rebases in each Text, Color and Never witness table, including the
conformance descriptor, associated references and four method thunks.
Swapping the Text single and list targets in a scratch copy of the
decoded rows failed the first method check.

Original Apache-2.0 research using public Swift protocol shapes and
measured references from the pinned Ghostty main. No binary included.
