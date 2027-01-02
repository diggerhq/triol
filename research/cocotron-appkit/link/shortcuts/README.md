# SwiftUI shortcut ABI for Ghostty

Research only. Keep this partial image out of the guest store. The pinned
Ghostty 1.4.0 ARM64 executable has 654 required chained imports at SwiftUI
ordinal 22. This image covers the 32 directly on KeyEquivalent, EventModifiers
and KeyboardShortcut. The other 622 include View.keyboardShortcut and its
opaque result descriptor. This does not establish startup order or launch.

From research/cocotron-appkit, use a fresh output directory outside the tree
and the [verified Ghostty cache](../../../../integration/ghostty/README.md).

```sh
python3 -IB link/shortcuts/check.py "$scratch/shortcuts" --arm64
```

Append `--thin /path/to/ghostty-arm64` to use a local slice. Either route
requires SHA-256 `45580c2ba25c9c3d8ea5b900521af8364776b5c3f54c066137a6d10b440f3a80`.
Omit `--arm64` for link and import checks alone. Swift 6.4.2 and LLVM 21.1.8
produced `864f83107863171297f6d92740719e403a99b30f80b3bf35b6100fdf2b987682`
in repeated builds. QEMU user mode 11.1.2 returned 0 for the linked code
and 71 with retains suppressed.

## Scope and origin

Original Apache-2.0 implementation based on public SwiftUI key names,
AppKit function-key values, Swift's [ABI documentation](https://github.com/swiftlang/swift/tree/main/docs/ABI)
and the unchanged MIT-licensed Ghostty client's calls. No SDK or framework
input. The compiler generates descriptors, accessors and value witnesses
for our own resilient layouts. The frozen modifier word uses NSEvent flag
positions. Assembly returns inline Swift UTF-8 strings and assumes the
16-byte key followed by an 8-byte modifier word verified by the harness.
Key values and modifier bits are implementation assumptions, not a native
macOS comparison. The two Character words are opaque to the initializer.
Reflection of their private storage differs from SwiftUI.

Client observations from llvm-objdump --macho -d on the pinned slice

- 0x1000448e0 requests shortcut metadata, then reads the witness table
  at -8 and size at +64. 0x100054920 loads the optional tag reader at +48.
- 0x1000493e0 passes inline p in x0/x1 and key storage in x8.
- 0x1000d0c94 consumes a key address in x0 and command mask in x1 with
  the result in x8. The key getter takes x20 and x8. At 0x1000d0cbc
  the Character getter takes x20 and returns x0/x1.

Core.tbd declares three link-time Swift core imports for testing only.
The Linux harness embeds the linked text unchanged and applies its data
fixups with recording retain/release functions and an unused integer
witness placeholder. It checks both optional tags, descriptor identity,
sizes, a sentinel reference above the reserved low address range, all
named values and actions. It does not load the Darwin runtime, validate
real heap storage or run Ghostty. See the adjacent [AppKit overlay](../overlay/README.md)
for the separate application entry point.
