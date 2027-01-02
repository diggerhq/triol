# Integer interpolation in localized keys

From research/cocotron-appkit with Linux Swift 6.4.2 and LLVM 21.1.8 run

    python3 -IB link/ui_localized/check.py --thin /path/to/ghostty-arm64

The native client uses a separate library with library evolution enabled.
The ARM64 object uses the retargeted Linux Swift interface. Its public
definitions must match all seven key imports and both integer witnesses
in the pinned main's strong SwiftUI imports. This checks names only.
Keep diagnostic objects out of the guest.

A caller supplies the translation lookup. A missing entry falls back
to the original. Plain literals preserve percent signs. Interpolated
keys escape literal percent signs and retain the typed integer arguments.
Translations may reorder, repeat or omit arguments. Use either sequential
or one-based positional placeholders and keep each original specifier.
Signed and unsigned decimal and unsigned hex spellings are listed in
Key.swift. All conversions use the full Swift integer width. Invalid
indexes, mismatched types and unsupported formats return nil.
Forcing every positional index to zero failed the translation assertion.

This original Apache-2.0 experiment uses public API shapes and measured
names. The protocol requirement and storage are local choices. Bundle
lookup, plural rules, locale-specific digits, Darwin layout and witness
compatibility, rendering and guest execution remain unverified.
