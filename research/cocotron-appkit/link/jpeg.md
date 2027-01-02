# Native JPEG bindings for Onyx2D

Run [the Onyx2D build](onyx.md) first. Run the following from
research/cocotron-appkit with the same unwrapped LLVM 21.1.8 tools,
CMake and Ninja. Use fresh directories outside the repository.

```sh
git clone --depth 1 --branch 3.2.1 https://github.com/libjpeg-turbo/libjpeg-turbo.git "$scratch/jpeg"
python3 -IB link/jpeg.py "$scratch/src" "$scratch/jpeg" "$scratch/onyx" "$scratch/jpeg-out" --jobs 8
```

The probe builds libjpeg-turbo 7b499378 for ARM64 Darwin with the pinned
Darling headers, portable C code and the v6.2 ABI. It links the 17 requested
exports from the static archive. The diagnostic install name is local to
this test. Both JPEG consumers are recompiled with the provider's headers.
Omitting DARLING selects the native free path. LIBJPEG_PRESENT keeps
the encoder enabled. The original encoder's four direct calls to free
become five and its ELF lookup disappears. The decoder imports stay
unchanged.

The libjpeg.62.dylib diagnostic (77101036) has 17 flat imports including
malloc, free and stdio. To check a strict provider link too, append
`--sdk "$sdk"` with I02 libSystem.B.dylib and its dependencies in their
library tree. The default run needs no I02 libraries.

Onyx2D (cc49775f) retains 1,562 exports and binds 17 strong JPEG imports
at ordinal one. Of the original 345 flat imports, 327 remain, including
the weak vchroot lookup. No __elfcalls import remains. These counts are
independent of the font and ColorSync diagnostics.

The default strict attempts fail on unresolved symbols. The probe saves
the errors and uses dynamic lookup for host inspection. Keep the outputs
out of the guest store. These checks do not exercise encoding or decoding.

This software is based in part on the work of the Independent JPEG Group.
See libjpeg-turbo LICENSE.md and README.ijg for the IJG and BSD-3-Clause
terms. No upstream sources or binaries are included.

## Combine with PNG and zlib

Run [the GIF decoder check](gif.md) and reuse its output alongside the Onyx2D and JPEG outputs. The pinned Darling checkout needs
its src/external/zlib submodule at f24da17e. Use the upstream PNG
configuration header and scalar implementations in both libraries.

```sh
git clone --depth 1 --branch v1.6.59 https://github.com/pnggroup/libpng.git "$scratch/png"
python3 -IB link/png.py "$scratch/src" "$scratch/png" "$scratch/onyx" "$scratch/jpeg-out" "$scratch/gif-out" "$scratch/codecs" --jobs 8
```

The two new providers each compile 15 units. PNG binds ten zlib names.
Onyx2D keeps all 1,562 exports, binds 17 JPEG, 39 PNG, four GIF and five zlib
names, and keeps 279 flat imports. These are isolated codec results.
The checker rejects provider swaps, changed strength or any new flat
name. The PNG and zlib diagnostics have 30 and 18 flat imports
respectively. Pass the same optional `--sdk` to all three scripts to require
strict provider links against a local I02 tree with the pinned libz.1 (5f691017). Onyx2D itself still
requires dynamic lookup. Keep these artifacts out of the guest store.

### Reproducing the link order

Sort the 101 original Onyx2D objects by filename before substituting the
two JPEG objects and the GIF reader in place. Sorting after substitution
groups the objects by scratch directory and changes their link addresses.
The offline regression reverses the directory order and checks each slot.

With LLVM 21.1.8, reversing the Onyx2D, JPEG and GIF directory order gave
byte-identical Onyx2D outputs for each build. The standalone JPEG and GIF
checks already used this order.

| Provider selection | Onyx2D SHA-256 |
|---|---|
| JPEG alone | `cc49775f2e23cd2aa3c68c0b16ba9459b921e8ffe25d84babe1220e5785ee348` |
| GIF alone | `8e037efd9a496e5d704399754cc99962e5108bc2da914deea0f339975778d3b6` |
| Combined with diagnostic zlib | `40adfb1abd0a9e894193b66c26c7ce6729db211b84e67f5df19c4500c1efb880` |
