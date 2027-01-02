# Environment and focus values

Run from research/cocotron-appkit on x86-64 Linux with Swift 6.4.2,
LLVM 21.1.8 and the pinned Ghostty ARM64 slice.

    python3 -IB link/ui_environment/check.py --thin /path/to/ghostty-arm64

Before #707 lands, pass --values with the absolute path to its
link/ui_values/Values.swift at 1aed0017. The native library includes both
sources. The ARM64 object uses Environment.swift as its primary file so
the 31 earlier value imports cannot count toward these 45 names.
The checker compares the exact intersection of public definitions and
strong SwiftUI imports with imports.txt. It uses the existing retargeted
Linux standard library interface for the object check only.

The native client checks typed defaults, explicit nil overrides, independent
copies, dismissal routing, repeated key-path updates, clearing focused
values and shared bindings. A negative control replacing the projected
binding's location with a copy failed the first ownership assertion.

These original Apache-2.0 types model snapshots on one thread. A caller
supplies the environment, focused values and any presentation dismissal
action. Without a presentation there is nothing to dismiss. A key without
an equality witness conservatively reports a change. FocusState stores
a shared location. It does not move a window's first responder. Automatic
view updates, graph integration, Darwin layout compatibility and execution
remain unverified. Keep diagnostic objects out of the guest store.

Ghostty imports the Environment descriptor and Content metadata but no
Environment initializer or wrapped-value accessor. This is consistent
with client-side construction, though it does not establish the layout.
The frozen wrapper stores just Content. Keep the key-path declaration
and call resolved(in:) on it for each new snapshot. Resolving an already
captured value preserves that value. The native client compares size,
stride and alignment for four payloads against Content. Adding a second
stored Int failed the size check. These comparisons only test our types.
