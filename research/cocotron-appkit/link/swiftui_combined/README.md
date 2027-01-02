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
