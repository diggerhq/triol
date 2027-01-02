# Same-filesystem font paths in ARM64 Onyx2D

In the [Onyx2D build](onyx.md) FreeType and Fontconfig use host paths.
When both are native Darwin libraries in the same filesystem, those paths
need no host translation. The unmodified object still imports the weak
`___darling_vchroot_expand`, which prevents strict linking against L04.

The probe checks the original file digest and selects the existing native
branch of just the path guard in a scratch copy. Other DARLING features
such as font registration stay enabled. The unit loses the weak lookup
and its use of strncmp. Other objects still import strncmp. All 1,562
exports must match and the isolated relink retains 344 flat imports.

From research/cocotron-appkit, with the original headers and LLVM 21.1.8:

```sh
python3 -IB link/native_paths.py "$scratch/src" "$scratch/onyx" \
  "$ft_include" "$fc_include" "$scratch/native"
```

For a combined strict link, append the following arguments to the command
using a fresh output directory. The first four paths are the I02 runtime
tree and the output directories of [JPEG](jpeg.md), [GIF](gif.md) and
[TIFF](tiff.md). The final seven are strict ARM64 library files in the
order shown, including the native font libraries and [ColorSync](profiles.md).
The SDK supplies zlib, Foundation, CoreFoundation, objc and libSystem.

```sh
--strict "$sdk" "$jpeg_out" "$gif_out" "$tiff_out" \
  "$jpeg_lib" "$png_lib" "$gif_lib" "$tiff_lib" "$ft_lib" "$fc_lib" "$color_lib"
```

The native JPEG encoder also removes the ELF allocator dependency. The
combined check requires all 343 remaining imports to bind strongly across
12 providers. Minimum deployment version warnings need separate review.
Host inspection only. Do not stage these images. Neither font access
nor drawing is exercised.
