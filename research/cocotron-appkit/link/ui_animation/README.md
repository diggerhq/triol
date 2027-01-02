# Animation and transaction host check

From this directory, with Linux Swift 6.4.2 and LLVM 21.1.8 on PATH, use the
L15 compiler cache, isolated concurrency build from #684, signed SDK root,
pinned Ghostty 1.4.0 ARM64 main and a fresh output path outside the tree.

```sh
python3 -IB check.py "$CACHE" "$RUNTIME" "$SDK" "$THIN" "$SCRATCH/animation"
```

The Linux client imports a separately compiled Swift 6 library with the
existing Binding implementation. It samples cubic timing curves by solving
for elapsed time, checks a zero-velocity spring across all damping regimes
and tests forward and reversing cycles. It observes the active transaction
inside a binding write, nested nil animation, throw recovery, inherited
task and detached task. In scratch, replacing the animation assignment in
withAnimation with nil failed the nested restoration assertion.

The ARM64 build uses only Animation.swift, installed Swift and _Concurrency,
and the target math header. The filtered image exports the seven strong
ordinal 22 names in imports.txt. Two builds yielded SHA-256
`54874b4515492c138f9f27ce7dc3eb79b29e08cd24879d7187d31f560f728255`.
The checker verifies 31 bind sites, 63 rebases and 22 strong imports
(12 Swift core, five concurrency, two Objective-C, three libSystem math).
Each provider omission must fail on its exact names. Inspect trace.json,
inputs.json and bindings.json for module paths, input hashes and ordinals.

The sampling and current-transaction SPI are host observation points.
Spring blend duration participates in value identity. Retargeting, frame
scheduling, view modifiers and rendering are outside this experiment.
Repeating springs use an explicit cycle length. The default here uses
spring(). Task-local inheritance describes this implementation. Host
behavior and matching names do not establish Apple ABI compatibility.
Keep the partial image out of the guest. No app ran.

Original Apache-2.0 experiment based on public SwiftUI API shapes,
standard cubic Bézier and damped oscillator equations and symbol names
measured from the pinned main. No SDK content or binaries included.
