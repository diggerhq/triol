# CoreTransferable protocols

Run `python3 -IB check.py --thin "$thin"` here with Linux Swift 6.4.2,
llvm-nm and the pinned Ghostty ARM64 slice. Without `--thin`, the check
uses the cached DMG from integration/ghostty.

The Linux client exercises the static representation and body getters
through generic code, and the single-expression builder rejects a
representation for an unrelated item. The ARM64 check adapts the Linux
Swift interface for object inspection and compares public names to
Ghostty's strong ordinal 16 imports. Five match. DataRepresentation
and the NSItemProvider extension account for the other five. No tuple
composition, data exchange, runtime compatibility or guest launch is tested.
Keep the diagnostic object out of guest images.

The original implementation uses public Swift declarations from Apple's
[Transferable](https://developer.apple.com/documentation/coretransferable/transferable)
and [TransferRepresentation](https://developer.apple.com/documentation/coretransferable/transferrepresentation)
documentation. The name vector comes from the pinned Ghostty 1.4.0 main.
