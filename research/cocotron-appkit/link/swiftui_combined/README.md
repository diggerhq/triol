# Combined SwiftUI host check

Link the shortcut and layout objects into one ARM64 Mach-O with the SwiftUI
install name. Research only. Keep the image out of the guest store.

From the Triol root with Swift 6.4.2, LLVM 21.1.8 and QEMU user mode 11.1.2,
use fresh scratch directories outside the checkout. With both components
in the current tree, omit the two root options and the worktree setup.

```sh
scratch=$(mktemp -d)
git fetch origin refs/pull/646/head refs/pull/647/head
git worktree add --detach "$scratch/keys" 290af254c8ad946903e4a012989783d59960566c
git worktree add --detach "$scratch/layout" 240f7968518025740bdd8998913f50a1d1a70c5f
python3 -IB research/cocotron-appkit/link/swiftui_combined/check.py "$scratch/out" \
  --shortcuts-root "$scratch/keys" --layout-root "$scratch/layout" \
  --thin /path/to/ghostty-arm64 --arm64
```

Omit `--thin` with the [verified archive cache](../../../../integration/ghostty/README.md).
Omit `--arm64` for link checks alone. The existing component checks remain
independent. Before combining, the standalone layout check at 240f7968
reproduced SHA-256 `43ded9251533a0c5da9d209da3153c5ccbfc6a17b7a42fc7391ec08c7a3b42ee`,
24 required exports and ARM64 statuses 0 and 11.

## Evidence and limits

Two builds against the pinned Ghostty 1.4.0 ARM64 slice produced SHA-256
`50a9eb7c786871fd12dfecf4382754f33a7e55007ea74809b629fb77a88ef065`.
The export trie matched the disjoint union of 32 shortcut and 24 layout
imports at ordinal 22. Omitting either component failed the link. Both
callers passed at the combined offsets, swapped edges exited 11 and
disabled retains exited 71. The only imports are the three Swift core
symbols from the shortcut test declaration. QEMU exercises the linked
instructions with recording bindings. No Darwin runtime or app ran.

598 other strong SwiftUI imports remain. Binding and State in #649 are
object-level research. To add them, extend the family and object maps
together, check their 14 imports against the pinned client and review
additional runtime bindings and fixups before expanding the harness.
The existing two-page shortcut harness assumes one chained data page.
No dynamic lookup fallback is enabled.

Original Apache-2.0 checker using the existing Triol probes and component
harnesses. No SDK or third-party implementation included.

## Strict L15 host build

For a separate signed ARM64 link, use the [L15 concurrency installation](../../../../runtime/swift/README.md#optional-darwin-concurrency-build),
its original compiler cache, a guest SDK root containing the real signed
libobjc, libSystem and libsystem_malloc, and LLVM 21.1.8. From
`research/cocotron-appkit`, supply a fresh output directory per run.

```sh
python3 -IB link/swiftui_combined/sdk.py "$L15_CACHE" "$CONCURRENCY_OUT" \
    "$GUEST_ROOT" "$THIN" "$scratch/base"
python3 -IB link/swiftui_combined/sdk.py "$L15_CACHE" "$CONCURRENCY_OUT" \
    "$GUEST_ROOT" "$THIN" "$scratch/extended" \
    --values "$VALUES_CHECKOUT/research/cocotron-appkit/link/ui_values/Values.swift"
```

The base compiles the existing shortcut source with its Builtin ABI
declarations and assembles Constants.S and Values.S. BindingState.swift
uses the installed ARM64 Swift and concurrency modules in Swift 6 mode.
The optional second command adds #707 at 1aed0017 with Sendable
SubmitTriggers, also in Swift 6 mode. The compiler trace checks module
provenance for both standard-library consumers. Neither
link uses Core.tbd, a retargeted Linux interface or recording bindings.

| Measurement | Base | With #707 |
| --- | ---: | ---: |
| Unrestricted exports | 85 | 242 |
| Exact ordinal 22 strong exports | 70 | 101 |
| Strong names still missing of 654 | 584 | 553 |
| Chained bind sites | 24 | 82 |
| Rebases | 54 | 191 |
| Repeated SwiftUI SHA-256 prefix | 134b1bea | 5cd35aa9 |

The base names cover 32 shortcuts, 24 layout values and 14 Binding and
State imports. All 62 weak imports remain outside these sets. Swift Core
supplies 22 or 80 names, libobjc supplies `__objc_empty_cache` and libSystem
reexports `_free` from libsystem_malloc. Each group and each direct provider
is omitted separately. The link must fail on exactly its missing names.

Inspect `exports`, `extra`, `bindings`, `remaining`, `weak` and `inputs.json`
in each output directory. The binaries are host analysis artifacts only.
Keep both out of guest images. These checks measure names and fixups.
They do not test SwiftUI ABI compatibility, rendering or app startup.
