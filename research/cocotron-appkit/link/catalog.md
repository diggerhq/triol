# CoreUI catalog imports

Use the [AppKit baseline](README.md), LLVM 21.1.8 and a native C compiler.

```sh
git -C "$scratch/src/darling" submodule update --init --depth 1 src/external/lzfse
python3 -IB link/catalog.py "$scratch/src" "$scratch/work" "$scratch/catalog"
```

Compile ten units from the pinned Darling CoreUI sources in scratch.
CUICatalog and CUINamedLookup carry GPL-3.0-or-later notices. Exclude
only the trailing generic forwarding methods and their helper header
from digest-checked scratch copies. Unsupported selectors may raise.

CUICarStore requests COMPRESSION_LZFSE. Build the pinned BSD-3-Clause
LZFSE decoder with a single buffer entry point. Other algorithms fail
with zero bytes. The native check compresses 16 KiB of generated data,
requires byte-identical decoding, and rejects an unknown algorithm and
a corrupted block header. It does not load an asset catalog.

For independent linking, compression.inputs contains the ARM64 objects
and export flags. The isolated libcompression.dylib 442b0970 has nine
flat imports. Link CoreUI.inputs with that provider, CoreGraphics,
ImageIO, Foundation, CoreFoundation, objc and System. CoreUI b8a4c3cf
binds the decoder and has 71 remaining flat imports. The baseline
AppKit 49560e79 binds the catalog, image, PDF and SVG classes and
retains 1,056 flat imports.

Keep the diagnostic images on the host. The ARM64 code has not run.
