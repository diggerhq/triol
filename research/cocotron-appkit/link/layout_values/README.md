# Ghostty SwiftUI layout values

This standalone ARM64 SwiftUI diagnostic implements 24 required functions
from Ghostty 1.4.0. Keep it out of the guest store. Its install name matches
the framework at ordinal 22, but it supplies only these layout values.

From the repository root with Python 3, Clang, LLD, llvm-objdump and
qemu-aarch64, use a fresh output directory outside the checkout.

```sh
scratch=$(mktemp -d)
python3 -IB research/cocotron-appkit/link/layout_values/check.py "$scratch/work" \
  --thin /path/to/ghostty-arm64
```

Alternatively omit `--thin` with the verified archive cached by
[integration/ghostty](../../../../integration/ghostty/README.md) and 7-Zip installed.
Both paths require ARM64 SHA-256
`45580c2ba25c9c3d8ea5b900521af8364776b5c3f54c066137a6d10b440f3a80`.
With LLVM 21.1.8 and QEMU 11.1.2 both produced identical SwiftUI images
with SHA-256 `43ded9251533a0c5da9d209da3153c5ccbfc6a17b7a42fc7391ec08c7a3b42ee`.

The check compares the export trie to the strong chained imports for the
five selected types. Four weak Edge.Corner.Style imports (two functions and
two metadata symbols) have a [separate diagnostic](corners/README.md).
A freestanding Clang swiftcall
caller invokes the unchanged Mach-O code at the exported offsets under
Linux ARM64 user emulation. It exits 0 and must exit 11 when the caller
swaps the top and bottom targets.

## Evidence and limits

Original Apache-2.0 code based on public SwiftUI interfaces and observations
of the pinned client's imports and call sites. No SDK or framework code is
required. Addresses refer to the unslid main executable.

- [Edge.Set](https://developer.apple.com/documentation/swiftui/edge/set)
  takes a tag in w0 at 0x10006faac and a raw byte at 0x10007316c.
  The test checks all four valid tags, seven masks and all 256 raw patterns.
- [Alignment](https://developer.apple.com/documentation/swiftui/alignment)
  returns x0 and x1 at 0x100018b3c. Horizontal and vertical center each
  return x0 at 0x100018a6c and 0x10001918c. The nine pairs share six
  distinct image-local keys. They support identity comparisons within this
  provider only. They are opaque values, never Swift metadata to dereference.
  A layout engine would need to recognize these keys.
- [UnitPoint](https://developer.apple.com/documentation/swiftui/unitpoint)
  uses d0 and d1 (see 0x10006f080). The test checks both coordinates
  for topLeading, center and bottomTrailing.

This verifies the calling convention and local value relationships. It
does not run the Darwin loader, Ghostty, layout or rendering.
