# Observable objects with Combine

Host-only follow-up to #720. Both builds use the U13 OpenCombine Sources
tree pinned by link/combine.py and the real C++ helpers. The Linux test
builds a separate client against the wrappers and their SwiftUI dependencies.
The ARM64 build adds Objects.o to the #720 combined link and uses the signed
native Combine provider. It does not stage or execute either ARM64 image.

## Run

Use the Swift 6.4.2, LLVM 21.1.8 and L15 inputs from #720, plus clang++
and libstdc++ on Linux. From research/cocotron-appkit with the local U13
git objects available:

```sh
scratch=$(mktemp -d)
python3 -IB link/native_combine.py "$CACHE" "$RUNTIME" "$THIN" "$scratch/combine"
python3 -IB link/ui_observation/check.py "$CACHE" "$RUNTIME" "$SDK" "$SRC" \
  "$THIN" "$FONT_OUTPUT" "$BASE_OUTPUT" "$TRANSACTION_OUTPUT" \
  "$TRANSACTION_DIR/pins.json" "$BINDING_DIR/BindingState.swift" \
  "$scratch/combine/Combine" "$scratch/out"
```

TRANSACTION_DIR is link/ui_transaction from #720, TRANSACTION_OUTPUT its
fresh output, BINDING_DIR link/ui_binding_layout from #719 dea0fbf7.
The first command can be skipped when reusing the pinned signed Combine.

## Behavior and limits

ObservedObject projects ReferenceWritableKeyPath members through live
bindings. A host calls observe and owns the cancellable. The Linux client
checks the values seen before @Published changes, cancellation and retention
through the last binding. EnvironmentObject explicitly updates from typed
EnvironmentValues snapshots. Replacement changes its generation and leaves
previous snapshots intact. Missing and removed lookups fail in separate
processes with the model type in the diagnostic.

The snapshot host chooses identity and generation semantics. No automatic
view invalidation or Apple graph layout is established. The pinned caller
stores x0 and x1 at 0x100060264 after ObservedObject initialization and
saves both at 0x100018cd8 after EnvironmentObject initialization. It uses
x0 for projection at 0x1000c97c0 and supplies x8 for the binding at
0x1000c97e0. Objects.ll checks the corresponding ARM64 result shapes.
These observations do not prove field semantics or ownership compatibility.

The signed link reached 280 of 654 strong names. Removing Objects.o lost
exactly seven names. Removing Combine lost exactly six names, all present
in its export trie. 273 strong imports, 330 bind sites and 890 rebases.
Observed SHA-256
`82cd2b73bf39a3057b2d0b534a77c74d8c281dfe8c9048068bf2ebefe8716e5e`.

Original Apache-2.0 wrapper experiment based on public interfaces and
measured call sites. OpenCombine is MIT licensed and built in scratch only.
