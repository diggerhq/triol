# Ghostty 1.4.0 SwiftUI Binding and State

Run from this directory on x86-64 Linux with Swift 6.4.2, llvm-nm 19,
Python 3, curl and 7zz. The first command populates the existing
[Ghostty probe](../../../../integration/ghostty) cache. For a cached DMG
omit the flag, or use `--thin /path/to/ghostty-arm64` for the same slice.

```sh
python3 -IB check.py --download
```

The probe verifies SHA-256 before reading the ARM64 chained imports.
`imports.txt` lists the 14 SwiftUI Binding and State names from the
[corpus matrix](../../../v2-demand/matrix.tsv), checked against the exact
strong imports at ordinal 22. Additional compiler-generated definitions
are allowed. A Linux client imports a separately built resilient SwiftUI
module and exercises real Swift closures, property wrappers and writable
key paths. Removing the member setter's `write(root)` in scratch caused
the first client precondition to fail. The constant binding ignores writes.

For the ARM64 name check only, the script retargets a temporary copy of the
installed open-source Swift standard library interface, dropping a back
deployment attribute and two unavailable x86 Float80 bodies. This step
is toolchain-specific. It produces a relocatable Mach-O object without
an Apple SDK. The check neither links a Darwin runtime nor runs ARM64 code.
Matching names cannot establish binary layout or calling compatibility.

State models an already live location. Copies share it, separate initializers
allocate separate locations, and bindings keep it alive. There is no view
graph, uninstalled-state behavior, transaction propagation, invalidation or
synchronization. Use from one thread. This is original Apache-2.0 research
code based on public SwiftUI interfaces and repository symbol data. No app
or toolchain bytes are committed. Keep outputs out of the guest store.
