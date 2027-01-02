# FreeType and HarfBuzz bindings

Run the [Onyx2D diagnostic](onyx.md) first. With the same unwrapped LLVM
21.1.8 tools, run these commands from research/cocotron-appkit. Use fresh
scratch directories outside the repository. This build uses the pinned
Darling headers and its libc++ submodule, with no Apple SDK.

```sh
git clone --depth 1 --branch VER-2-14-1 https://github.com/freetype/freetype.git "$scratch/ft"
git init "$scratch/hb"
git -C "$scratch/hb" fetch --depth 1 https://github.com/darlinghq/darling-harfbuzz.git bb9801b92b568ba84df446aadff3a1e18bcb6302
git -C "$scratch/hb" checkout --detach FETCH_HEAD
python3 -IB link/engines.py "$scratch/src" "$scratch/engines" \
  "$scratch/ft" "$scratch/hb" "$scratch/onyx" \
  "$scratch/graphics" "$scratch/fonts" --jobs 8
```

FreeType 2.14.1 uses the default modules including SFNT and variations,
with the portable system and debug units. HarfBuzz 15.2.0 uses its
amalgamation and exports only the 48 names requested by CoreText.
The library IDs and versions here are local diagnostic choices.
The consumers retain the header versions in the preceding probes.
The checks cover symbol binding only. ABI compatibility, rendering and
shaping behavior are untested.

All five strict links must fail with undefined symbols. The script saves
the errors and relinks with dynamic lookup for inspection on the host.
**Keep these files out of the guest store.**

| Image | Direct exports | Strong bindings | Flat imports |
|---|---:|---|---:|
| FreeType | 570 | none | 31 |
| HarfBuzz | 48 | none | 40 |
| Onyx2D | 1,562 | 46 FreeType | 299 |
| CoreGraphics | 1,567 | 383 Onyx2D | 322 |
| CoreText | 556 | 47 CoreGraphics, 33 Onyx2D, 9 FreeType, 48 HarfBuzz | 196 |

The union of the two FreeType consumers contains 47 names. CoreText adds
FT_Get_Kerning. The checker compares each chained import to the original
name, expected library ordinal and strength, including the flat remainder. Onyx2D keeps the original weak
flat reference to ___darling_vchroot_expand. All other references are strong.

This research uses the FreeType project (https://freetype.org, FreeType
License, see docs/FTL.TXT) and HarfBuzz (Old MIT, see COPYING and individual
notices). No upstream sources or built images are included.
