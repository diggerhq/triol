# U15 · SwiftUI core

Claimed on worker/U15 for the speculative first slice of
[U15](../../../first-wave/next/U15.md). The worker report lives in the PR.
The shared brief and queue belong to the coordinator.

Scope is a single-threaded Swift source implementation with keyed reconciliation,
dependency tracking and stack layout. The host replay is separate from the
pending guest and native comparison.

Run `frameworks/SwiftUI/core/check.sh` from the repository root with Swift 6
and its Observation module on Linux. No package downloads. The test compiles
the sources together as one executable in Swift 5 language mode.

## Update contract

- One Scene owns a root and one WindowHost. Activate by full key path, then
  update. Close releases the tree. Mutate on one thread between passes only.
- Each View builds ordered Child values. A key and concrete view type under
  the same parent retain a Context across moves. Use stable, distinct state
  slot names within it. Removal or type replacement drops the slots.
- Include all body inputs in equality. Reference models may compare by
  identity when reads use Observation. Body evaluation tracks reads and
  subscribes again on the next invalidation. Environment values are injected
  explicitly as shared cells. A leaf carries display text and an optional
  action. Layout always walks the tree, even when body evaluation is skipped.
- The synthetic v0 trace in tests/expected.txt was captured locally from
  tests/events.txt and reviewed for state retention, frame positions and
  update scope. Columns are event, comma-separated body paths (empty for
  idle), presentation count, extent and ordered x,y=text cells. Close records
  the close count. This is a regression fixture, never a native baseline.
  The mutant adds a real read to a constant sibling. It must change only
  the trace on three collection mutations.

## Missing integration

From the repo root run
`git ls-tree HEAD -- research/swiftui-abi frameworks/{AppKit/layout,QuartzCore/core,Combine}`
in Bash. No entries at the U15 base. U14 PR #171 recommends a layer tree
in an AppKit host. TestWindow only records presentations. Character counts
are synthetic widths. No graphics, real NSWindow, Combine bridge, automatic
environment lookup, Apple ABI exports or guest trap transport are present.
The host fatal diagnostic uses synthetic launch 1. A guest adapter must send
unsupported operations to the kernel for the real launch record.
