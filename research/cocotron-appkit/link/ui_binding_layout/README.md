# Binding and State with inline values

Run `python3 -IB check.py` here on x86-64 Linux with Swift 6.4.2 and GNU nm.
The checker builds a separate SwiftUI library with the animation source,
checks the 14 names in ../binding_state/imports.txt and runs three clients.
For combined builds replace the original BindingState.swift and recompile
consumers. Keep the two implementations separate.

## Evidence

The [pinned Ghostty](../../../../integration/ghostty) ARM64 slice has SHA-256
`45580c2ba25c9c3d8ea5b900521af8364776b5c3f54c066137a6d10b440f3a80`.
Inspect the calls with llvm-objdump -d and match the stubs with
llvm-objdump --macho --indirect-symbols.

- At 0x1000802e8 Binding.init(get:set:) writes through x8 at sp+0x30.
  The caller loads a Double at sp+0x40 and two words at sp+0x30.
- At 0x100043e24 State.projectedValue returns two words and a byte at +16.
- At 0x100043c70 Binding.constant returns four words.
- At 0x1000431ac and 0x1000431c4 consecutive State results start 16 bytes apart.

Two stored closures put closure data at +16. This alternative uses a transaction
and a shared location followed by the initial value. Construction reads once.
Later reads and member writes use the live location. Member bindings inherit
the recorded transaction. Setters still run in the caller's ambient scope.
State retains its initial value separately from its shared mutable location.

These observations constrain sizes and offsets. They do not establish header
semantics, ownership, graph installation or guest compatibility. This is an
original Apache-2.0 host experiment derived from the sibling value experiments.
