# Signed native ImageIO extension

Use LLVM 21.1.8, the [stock runtime, layout and guest inputs](../ui_draw/README.md),
the strict L04 SDK, Darling 2e20fd3d header SDK and the object directory
from [imageio.py](../imageio.py). UNITS is its imageio subdirectory.
The seven source units include native.m in place of ImageIOHEIF.m, plus
six ASTC decoder objects. Their hashes are checked before linking. Only
the objects enter this replay. Do not supply a diagnostic framework.

From research/cocotron-appkit with a new OUT path run

```sh
python3 -IB link/io_web/check.py "$RUNTIME" "$LAYOUT" "$SDK" "$UNITS" \
  "$OUT" "$HEADERS" "$TSTART" "$KERNEL"
```

The 10-name baseline must match the installed ImageIO byte for byte.
Expanding the export list enables 15 functions and 20 string keys from
extra.txt. The independent client must fail to link against the old
provider on exactly these 35 names. Existing bindings and dependency
order are preserved. New imports are strictly resolved and the ELF helper
is excluded. No shared SDK path is modified.

The generated two-pixel PNG tests dimensions, incremental and invalid
status, type filtering, a scaled thumbnail, and encoding to a data consumer
with decoded byte comparison. The client checks a guest file URL before
creation, after writing, and after unlinking. It checks the source list
excludes HEIC and AVIF. String identity alone says nothing about support
for hardware acceleration, cache policy or decoding every named format.
CGImageSourceCopyProperties here uses the first image. The test covers a
single-frame PNG and does not establish multi-image metadata parity.

Both standalone layouts passed at 5,274 pages with exit 37 on the #777
combined tree a9ad6365 and stock signed lookup. Baseline e29f80b1,
expanded 120454d0, client 05a348b3. No WebCore guest image.

## Optional host-only comparison

From the WebCore build directory, take the expanded strict ARM64 clang++
argument array with the #778 marker provider and #779 expanded providers.
Remove the ImageIO framework pair so the script can substitute both
versions. Leave the undefined policy to the script.

```sh
python3 -I "$ROOT/research/cocotron-appkit/link/io_web/delta.py" "$OUT" "${LINK[@]}"
```

Both links must fail on unresolved names. The recorded lists must differ
by exactly extra.txt with no additions. Measured 122 before and 87 after.
