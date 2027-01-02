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

## DataRepresentation

The native check builds the single data representation against L15's
installed Darwin modules (#684), the UTType output (#689) and the pinned
Data subset (#692). Use the matching #692 checkout for its Darwin module
map. The output directory must be fresh. Run here with Linux Swift 6.4.2,
Python 3, llvm-objdump and ld64.lld on PATH.

```sh
python3 -IB data_check.py "$L15_CACHE" "$CONCURRENCY_OUT" "$GUEST_ROOT" \
    "$DATA_OUT" "$DATA_CHECKOUT/research/cocotron-appkit/link/swift_data/darwin" \
    "$UTI_OUT" "$THIN" /tmp/transferable-data
```

On Linux the shared codec runs against Foundation.Data. It suspends,
round-trips empty and binary buffers and propagates distinct thrown errors.
On ARM64 the check builds the actual representation and separately links
a test client through the internal conversion methods. It rejects an
unrelated builder item and a non-Transferable generic argument. The
production export check excludes testing-only symbols.

The leaf stores the original UTType and both sendable closures. Treat
its Never body as unreachable. The UTType overlay wraps an immutable
Objective-C reference without declaring Sendable, so this import uses
Swift's preconcurrency compatibility. No callback thread safety was tested.

Eight of ten required names match, leaving NSItemProvider registration
and loading. This isolated link requires @rpath/DataSubset.dylib. Using
the original L04 Foundation alone fails on `_$s10Foundation4DataVMn`.
Omitting the UTType overlay also fails. Keep these outputs on the host.
The ARM64 client is linked only.

The public [DataRepresentation API](https://developer.apple.com/documentation/coretransferable/datarepresentation)
and the pinned client's import names inform the original implementation.
