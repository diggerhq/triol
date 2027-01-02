# U04 · AppKit text system

Speculative C11 editing core for a future NSTextView adapter. Coordinates are
UTF-16 code units. U03, Q03 and N06 integration and guest grading are pending.

Run `frameworks/AppKit/text/check.sh` from the repo root. The executable
compares host results with an original UTF-8 transcript (tests/expected.txt).
A second build removes the typing boundary in a temporary source copy.
Only the specific two-run failure with exit 42 counts as detection.

## Adapter contract

- Allocate TxView and TxLayout outside small thread stacks. Pass valid pointers.
  tx_begin starts a new session and invalidates all prior layout handles.
  Discard layouts before reinitializing a view or changing container metrics.
- TxStorage is plain text with a single selection. Spans are half-open. Edits
  reject malformed UTF-16, split scalars and capacity overflow before mutation.
  Up to 2048 units and 16 undo groups, oldest evicted first.
- Adjacent insert calls coalesce. The event owner calls tx_break_typing at a
  run boundary. Selection, replacement, composition and undo also end a run.
  Marked input uses a relative selection. Commit replaces the marked range,
  cancel restores the pre-composition text and selection. Field mode rejects
  line breaks and never wraps. Find selects the next exact match, optionally
  wrapping. No find bar UI, redo or explicit IME replacement range yet.
- TextKit 1 subset uses a container and scalar advance callback to break
  at LF or width. The TextKit 2 subset exposes revision-checked line fragments
  by document offset. No shaping, grapheme segmentation, bidi, attributes,
  incremental reflow or drawing. These are private C primitives, with no
  Objective-C class registration or application event delivery yet.
- Future dispatch must route unsupported selectors to tx_unsupported with
  the launch ID and a non-returning failure sink. The host harness captures
  its record. No guest trap transport or G8/G9 reference run is claimed.
