# U08 · Documents, panels and alerts

[Brief](../../../first-wave/next/U08.md) · speculative portable Rust core.
One controller per application. Panel cancellation leaves document state intact.
Only the trusted panel service chooses a target. File access must independently
enforce its authority, including on autosave. A failed write leaves edits dirty,
preserves the prior target and presents an alert. Recents track successful user
operations in most-recent-first order.

Run `frameworks/AppKit/docs/check.sh` from the repo root with Rust and rustfmt.
No Cargo dependencies. The test host consumes v0 panel replies from
`tests/panels.txt` in order. It checks the same actions with and without sandbox
grants. The synthetic grant is just a string and provides no real security.

## Integration boundary

- Bind a controller to a trusted application context. The Host adapter must
  route Open and Save to NSOpenPanel and NSSavePanel, authenticate sandbox
  replies via an out-of-process powerbox and return canonical absolute UTF-8
  identities. Reject aliases in the adapter. Syntax checks alone cannot resolve
  symlinks, case folding or volume identity. Bind access to the resolved file
  and caller across replacement, validate rights on each operation and release
  leases on drop. Recents are display history only and confer no access.
- Wire NSDocument byte serialization and editing on the application event loop.
  Call autosave on a timer tick. An untitled dirty document returns NeedsTarget.
  Explicit save asks for a destination. Close refuses dirty state unless the
  caller confirms discard. Max 128 open documents, 16 MiB each, 4096 path
  bytes and ten recent paths per controller. History lasts one session.
- Present NSAlert through U03. English messages are original placeholders.
  Route missing selector dispatch through unsupported_selector to a diverging
  T0 sink. No Objective-C bindings, window rendering or guest serial sink here.

## Host evidence

On Linux x86-64 with rustc 1.99.1, check.sh passed all six tests.
Input SHA-256 for tests/panels.txt is
`1142420190829b25927f00773f71d3d38b00259524cfa6cc2bd56f7b6a195ec7`.

- replay_panels opened /note and saved bytes 00 ff to /copy. Save As to
  /locked raised one ReadOnly alert. Cancellation preserved edits. Autosave
  wrote new to /copy only. Both variants passed.
- grants_checked_before_io_and_on_reuse denied absent, mismatched and revoked
  grants. duplicate_and_conflicting_targets preserved edits and refused
  overwriting another open document. failed_open_and_cancel kept history empty.
- bounded_recents evicted the oldest path. unsupported_stops observed the test
  panic with T0 UNSUPPORTED 1 appkit_document.

These are host results only. Reproduce the integration blocker at the base with
`ls -d frameworks/AppKit/controls frameworks/Foundation/files kernel/sandbox`.
All three adapters are absent. Independent G8 replay and reference grading remain open.
