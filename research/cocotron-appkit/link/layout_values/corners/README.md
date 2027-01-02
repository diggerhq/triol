# Ghostty Edge.Corner.Style

Standalone ARM64 research image for the four weak SwiftUI style imports in
Ghostty 1.4.0. Keep it out of the guest store. The image covers only the
style value passed to ConcentricRectangle, not that shape or its rendering.

Run here with Swift 6.4.2, LLVM 21.1.8, Python 3 and qemu-aarch64 11.1.2.

```sh
scratch=$(mktemp -d)
python3 -IB check.py "$scratch/work" --thin /path/to/ghostty-arm64
```

Omit `--thin` with the [pinned archive](../../../../../integration/ghostty/README.md)
cached and 7-Zip installed. Both runs verified the main slice SHA-256
`45580c2ba25c9c3d8ea5b900521af8364776b5c3f54c066137a6d10b440f3a80`
and produced byte-identical SwiftUI images with SHA-256
`de9bc9c9abce0b5f10a3b55bd6f1e6adbf53c83913e92e9c9a344e0d5e0d0c00`.

## What the client establishes

Observations from llvm-objdump on the pinned ARM64 main follow the macOS
26 availability check at 0x1000f87e8. The older path uses RoundedRectangle.

- At 0x1000f8820 the metadata accessor returns a pointer in x0. Ghostty
  loads the value witness table at -8 and reads the size at +64.
- At 0x1000f88a8 the literal initializer receives 8 in x0 and writes
  through x8. The client uses witness +56 to set optional tag 0 with
  one empty case, then calls concentric at 0x1000f88cc with the optional
  address in x0 and a separate result buffer in x8.
- Ghostty destroys the optional and passes the resulting style and true
  to ConcentricRectangle at 0x1000f88fc. The test stops before that call.

Original Apache-2.0 Swift and assembly based on these calls, the public
[Style interface](https://developer.apple.com/documentation/swiftui/edge/corner/style)
and [Swift ABI](https://github.com/swiftlang/swift/tree/main/docs/ABI).
An empty Edge namespace compiled separately with SwiftUI ABI naming preserves
the extension context. A minimal local Optional declaration supplies the
compiler's two-case type without importing an SDK. Neither module is a
general replacement for its namesake.

The resilient implementation stores an optional integer radius and a count
of concentric wrappers. The 24-byte size and field offsets are our own.
The Linux harness rebases the linked image's data pointers, checks descriptor
identity, size, stride, optional tags, copying, nesting and absent minimum,
and exits 0. Substituting nil for the client's explicit minimum must exit 71.
This exercises the provider's generated witnesses. It does not test runtime
lookup of Optional metadata, native SwiftUI storage or a Darwin launch.
