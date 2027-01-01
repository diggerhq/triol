# U08 · Documents, panels and alerts

[Brief](../../../first-wave/next/U08.md) · speculative portable Rust core.
One controller per application. Panel cancellation leaves document state intact.
Only the trusted panel service chooses a target. File access must independently
enforce its authority, including on autosave. A failed write leaves edits dirty,
preserves the prior target and presents an alert. Recents track successful user
operations in most-recent-first order.
