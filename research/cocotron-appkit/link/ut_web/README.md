# Opt-in WebCore type identifiers

Use LLVM 21.1.8, the [stock signed inputs](../ui_draw/README.md), the
strict L04 library SDK and the configured Darling 2e20fd3d header SDK.
Use the existing object cache for the two pinned providers. In UNITS put
the [UTType.m and generated tags.m objects](../uttype.py) under ut/ and
the strict LaunchServices objects under ls/ as listed in units.sha256.
The latter include the [local-only LaunchServices C and C++ units](../icons.py),
process and accessibility units. Keep both UTType.m.o files separate.
No original provider or shared SDK directory is modified.

From research/cocotron-appkit with a new output path run

```sh
python3 -IB link/ut_web/check.py "$RUNTIME" "$LAYOUT" "$SDK" "$UNITS" \
  "$OUT" "$HEADERS" "$TSTART" "$KERNEL"
```

The old export filters must reproduce the pinned images byte for byte.
The new filters retain all old exports and chained import sets. They add
16 UniformTypeIdentifiers names and three legacy LaunchServices strings.
Linking the client against the old filters must fail with exactly these
19 names. The signed standalone Objective-C client checks the strings
and identifiers including HEIC after initialization. A nil value fails.

Measured on the #777 combined tree a9ad6365 with stock pinned lookup,
4,826 pages on each layout, exit 37. LaunchServices moved from 42 exports
to 45 (dcabdde0), UniformTypeIdentifiers from 2 to 18 (f3e6b515).
The test covers these constants and identifiers only.

## Host-only WebCore comparison

Use the strict expanded WebCore clang++ argument array from the #778
comparison including its marker provider, one -framework UniformTypeIdentifiers
pair and no explicit undefined policy. In the build directory run

```sh
python3 -I "$ROOT/research/cocotron-appkit/link/ut_web/delta.py" "$OUT" "${LINK[@]}"
```

The checker substitutes both direct provider paths, records both complete
error lists and requires exactly the expected 19-name decrease. Measured
141 to 122. Neither incomplete WebCore link is used in a guest.
