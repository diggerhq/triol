# SwiftUI controls and navigation

Claimed [U16](../../../first-wave/next/U16.md) on worker/U16. The PR carries
the worker return. Shared ticket and queue edits belong to the coordinator.

## Replay on Linux

Run `frameworks/SwiftUI/controls/check.sh` with Debian trixie swiftlang and
the U15 core alongside this directory. For a checkout without U15, from the
repository root in Bash:

```sh
tmp=$(mktemp -d)
rev=b0832c328ce77b95c6961bee3143bc5dc49c70c5
git fetch origin "$rev"
git archive "$rev" frameworks/SwiftUI/core | tar -x -C "$tmp"
CORE="$tmp/frameworks/SwiftUI/core" frameworks/SwiftUI/controls/check.sh
```

The v0 synthetic vector in tests/expected.tsv gives mode, exit code and
expected model state. The replay switches between two visually identical
toggles with distinct bindings, cancels and commits a Unicode edit, picks
a size, opens a sheet via a menu and dismisses it. It also checks disabled,
hidden and closed actions. The wrong-binding run must change only the
decoy flag at the first state check. Duplicate row IDs must trap via U15.

## Scope

E04 ranks in research/v2-demand/ranked/U15.tsv include Text (23), Button
(83), Toggle (110), TextField (114), Picker (225), List (257), Form (483),
NavigationSplitView (572), Menu (600) and sheet (617). These are original
Swift factories returning U15 Child values. Build them in an observing body
and call Scene.update between events. Use stable unique row IDs. Groups
reconcile when rebuilt to refresh nested actions. Lists and pickers are
eager single-selection stacks. Commands have explicit enablement. A sheet
replaces the background subtree, so keep persistent state in the parent.
onDismiss runs for the close action only.

This is a host source slice. No binary SwiftUI exports, AppKit editing or
table bridge, native menus, key equivalents, window overlays, guest trap
transport or G9 reference comparison. tests/main.swift supplies a recording
window and scripted editor. U15 supplies the graph and fatal diagnostic.
No third-party source or artwork is included.
