# Fontconfig bindings for Onyx2D

Run the [engine diagnostics](engines.md) first. Use unwrapped LLVM 21.1.8,
Python 3.12 or newer, gperf 3.3 and fresh scratch directories. FT and EXPAT
point to the include directories containing ft2build.h (FreeType 2.15.0)
and expat.h (Expat 2.11.0). These headers supply declarations only.

```sh
curl -fsSL https://gitlab.freedesktop.org/api/v4/projects/890/packages/generic/fontconfig/2.18.4/fontconfig-2.18.4.tar.xz -o "$scratch/fc.tar.xz"
python3 -IB link/fontconfig.py "$scratch/fc.tar.xz" "$scratch/src/darling" \
  "$FT" "$EXPAT" "$scratch/onyx" "$scratch/engines" "$scratch/fc" --jobs 8
```

The script checks the archive SHA-256 before extraction, runs its table
generators in scratch and compiles all 30 C units with a local Darwin LP64
configuration. Only the 35 names requested by Onyx2D are exported. The
Fontconfig install ID and version are local diagnostic choices. FreeType
is the same ARM64 2.14.1 binary measured in the engine experiment.

| ARM64 image | Strong imports by library | Remaining flat | SHA-256 prefix |
|---|---|---:|---|
| libfontconfig.1.dylib | 19 FreeType | 105 | c3fea02e |
| Onyx2D | 46 FreeType, 35 Fontconfig | 264 | ca420996 |

Two fresh builds matched. The checker verifies the complete Fontconfig
import set, chained ordinals and strengths, including Onyx2D's existing
weak vchroot import. Expat headers warn about XML_GetCurrentLineNumber.
Eleven XML calls remain unresolved. Both strict links must fail with
undefined symbols. Inspect the .errors and .flat files on the host only.
Do not stage either diagnostic in the guest. This measures linkage only.
