# U09 frameworks/AppKit/pasteboard: NSPasteboard and drag and drop

`tirol-pasteboard` is the AppKit-side pasteboard and drag-and-drop core: a
`no_std` + `alloc` Rust crate with no dependencies and no `unsafe`. It sits on
the Y03 pboard service (`system/notify/`, PR #245) through the `Pboard` trait
and reports unimplemented entry points through the `Host` trait as
`T0 UNSUPPORTED <launch> <what>`.

Status: **host pass, guest and Mac gates blocked.** The Objective-C classes
(`NSPasteboard`, `NSPasteboardItem`, `NSDraggingSession` …) over U01 are not in
this slice; they are proposed as child U09-2.

## What is here

| File | What |
|---|---|
| `src/service.rs` | `Pboard`: the Y03 v0 client calls (clear, add, promise, fulfill, types, read, change count, provide requests), plus the paste-location call that Y03 v0 lacks (default `PB_UNSUPPORTED`). |
| `src/uti.rs` | Public UTIs, conformance graph, legacy pboard type names, filename extensions. |
| `src/pasteboard.rs` | `Pasteboard`: named boards, change count, ownership, items, declare/set/write objects, lazy providers, type negotiation, `readObjects` for strings, URLs and images with `file_urls_only` / `contents_conform_to`, legacy `NSFilenamesPboardType`. |
| `src/plist.rs` | XML property list of strings (filenames). |
| `src/promise.rs` | File promises: `NSFilePromiseProvider` item, receiver side with paste location and path containment check. |
| `src/drag.rs` | `NSDragOperation`, modifier restriction, `DraggingSource` / `DraggingDestination`, v0 drag control messages, per-process `DragClient`, window-server-role `Router`. |
| `tests/` | Multi-process worlds over a stub pboard server (`tests/common`). |
| `vectors/` | Independent Python model (`model.py`) and the generated `ops.tsv`, `uti.tsv`, `wire.tsv`; `entry_points.tsv` lists every entry point and its status. |
| `mutants.py` | 21 planted bugs on a scratch copy; each must fail a test. |
| `evidence/check.log` | Output of `./check.sh` at the result commit. |

## Run

```sh
frameworks/AppKit/pasteboard/check.sh   # Rust 1.90.0 + aarch64-unknown-none-softfloat, Python 3.10+, offline
```

It runs fmt, clippy `-D warnings`, the host tests, the aarch64 `no_std`
build, the model check of all vectors, the entry-point table check (every
unsupported row names a trap that exists in `src/`) and the mutants.

## Evidence (host only)

- Copy/paste text, PNG image and file URL between two app processes;
  lazy providers answered across processes; file promise written by the
  source into the receiver's paste location.
- Drag of text, image and file between two processes through the router:
  enter, update, exit, drop, operation negotiation with modifiers, source
  mask, `Ended` to the source, cancelled and refused drops.
- Negative controls: reading a type the source never provided returns `None`
  (both for the pasteboard and for drag data); stale change counts, dead
  owners, non-owner writes, hostile promised paths and unknown drag messages.

## Stubs

- `tests/common/mod.rs`: a stub pboard server with the Y03 v0 semantics
  (flat type list per board, promise port per clear, dead owner reads nil),
  plus a paste-location switch. Replaced by the real Y03 client over F04/F05
  Mach in child U09-1.
- The drag `Router` plays the window server; windows are rectangles in the
  test world. No real window server exists yet.

## Divergences and interface gaps

- **Item encoding.** Y03 v0 has one flat type list per board. Items are
  carried as item 0 by its own type names and item *i* ≥ 1 as `/<i>/<type>`
  (1 to 2 ASCII digits, no leading zero, *i* < 64). A multi-item field in Y03
  would replace this.
- **Paste location.** File promises need the receiver to tell the source
  where to write. Y03 v0 has no such call; here it is `set_paste_location` /
  `paste_location` on `Pboard`, and without it the receiver traps
  `pb_paste_location`. Needs a Y03 protocol addition (coordinator).
- **Refusal.** Y03 has no "provider refused" reply; a missing provider fulfills
  with empty data.
- Drag images, spring loading, formations, `currentHostOnly`, pattern
  detection, attributed strings and unique-name boards trap (see
  `vectors/entry_points.tsv`: 37 implemented, 3 partial, 12 unsupported).

Nothing here was compared with a Mac. The model restates the public
behaviour independently; it is not a capture.
