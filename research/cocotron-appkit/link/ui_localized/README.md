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

## ARM64 return convention

In the pinned slice, calls at 0x100019644 (literal) and 0x1000735b8
(interpolation) feed the localized Text initializer at stub 0x1008ed7b0.
Both callers mask bit zero of w2 and start the optional table name at x4.
The frozen key uses a String, a Boolean and an argument array. The flag
distinguishes a literal percent sign from an escaped interpolation with
zero arguments. The old resilient key used an indirect result. The IR
check covers the direct four-register return for both constructors.
The exact meaning of the flag in Darwin and argument element layout
cannot be inferred from those sites alone.
