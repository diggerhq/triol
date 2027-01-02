# Onyx2D bindings for CoreGraphics and CoreText

This host diagnostic uses dynamic lookup after each strict link fails.
Keep all three images out of the guest store. A bound import identifies
a provider but does not establish runtime behavior.

Run the [graphics](graphics.md) and [font](fonts.md) checks first. Reuse
their scratch directories and the pinned AppKit sources. From
`research/cocotron-appkit`, choose a fresh output directory and pass the
directories containing gif_lib.h, jpeglib.h, tiff.h, unicode/utypes.h,
png.h, fontconfig/fontconfig.h and ft2build.h respectively.

```sh
python3 -IB link/onyx.py "$scratch/src" "$scratch/onyx" \
  "$scratch/work/AppKit.flat" "$scratch/graphics" "$scratch/fonts" \
  -I "$GIF_INCLUDE" -I "$JPEG_INCLUDE" -I "$TIFF_INCLUDE" \
  -I "$ICU_INCLUDE" -I "$PNG_INCLUDE" -I "$FONTCONFIG_INCLUDE" \
  -I "$FREETYPE_INCLUDE" --jobs 8
```

The reference build used LLVM 21.1.8 with headers from giflib 6.1.3,
libjpeg-turbo 3.2.1, libtiff 4.7.2, ICU 78.3, libpng-apng 1.6.59,
Fontconfig 2.18.4 and FreeType 2.15.0. No host libraries are linked.

The script compiles all 101 Onyx2D units from the pinned CMake list, then
relinks the 79 graphics and 25 text objects. It checks the direct export
lists and every chained import in the two consumers, including load order,
library ordinal, strength and the remaining flat names.

| Image | Direct exports | Bound to CoreGraphics | Bound to Onyx2D | Still flat |
|---|---:|---:|---:|---:|
| Onyx2D | 1,562 | 0 | 0 | 345 |
| CoreGraphics | 1,567 | 0 | 383 | 322 |
| CoreText | 556 | 47 | 33 | 253 |

Each image has an `.errors` log for the strict attempt, an `.exports` list
and a `.flat` list. Onyx2D alone imports 46 FreeType and 35 Fontconfig
names. CoreText adds FT_Get_Kerning to the FreeType set. AppKit.matched
lists 24 overlaps with Onyx2D exports without relinking AppKit.
