# U17 · Printing and sharing stubs

[Brief](../../../first-wave/next/U17.md) · speculative portable Rust core, no Cargo dependencies.

`NSPrintOperation` renders an `NSView` to PDF. Tirol has no printers and no spooler, so printing always ends in
a PDF: through the Save disposition, `PDFOperationWithView:insideRect:toPath:printInfo:`, or the print panel's
Save as PDF. `NSSharingService` offers one working service, save-to-file (`org.tirol.share.save-to-file`). Apple
services resolve to objects that are never available and report failure, never success.

```
frameworks/AppKit/print/check.sh   # rustc + rustfmt; qpdf and poppler-utils optional (CI installs them)
```

| Path | What |
|---|---|
| `src/lib.rs` | Print info, pagination, drawing context, PDF 1.4 writer, print operation, sharing |
| `src/profile.rs` | PDF profile extractor (pages, media boxes, visible text runs) and tolerance grader |
| `bin/grade.rs` | `grade <pdf> <profile>` (0 pass, 1 diverge, 2 blocked) and `grade --extract <pdf>` |
| `tests/replay.rs` | Stub host (U08 panels and files, no printers), original views, 14 tests |
| `tests/receipt.profile` | Machine-readable vector: profile of the receipt print. A regression golden from this code, **not** a Mac reference |

## Behaviour

- **Print info** defaults: US Letter, portrait, margins 72 left/right and 90 top/bottom, horizontal Clip,
  vertical Auto, both centring flags on, scale 1.
- **Pagination**: Auto tiles the view into imageable-size pages, down then across, starting at the visual top
  (maxY unflipped, minY flipped). Fit scales the whole view so that axis fits one page; Clip keeps the first
  page on that axis. Centring applies only on an axis the view fits on one page, so a short last page sits at the
  top. Views with `knowsPageRange:` supply `rectForPage:`; a page larger than the imageable area is scaled down.
- **Drawing**: `Ctx` stands in for the current graphics context: colours, rectangles, paths, save/restore and text
  at a baseline origin. Flipped views get a flipped CTM with glyphs kept upright. Each page clips to its imageable
  rectangle.
- **PDF**: deterministic bytes, uncompressed content streams, the 12 Latin standard fonts with WinAnsiEncoding,
  classic xref. `-[NSView dataWithPDFInsideRect:]` gives one page exactly the rectangle's size.
- **Refusals** (operation returns NO, `error` set, nothing written): Spool with no printer (`NoPrinter`), panel
  cancel or Cancel disposition (`Cancelled`), write denied (`Io`), non-finite geometry, more than 1000 pages.
- **Sharing**: `sharingServicesForItems:` lists save-to-file only, for exactly one item. `sharingServiceNamed:`
  returns nil for unknown names and an unavailable service for ten Apple names (Mail, Messages, AirDrop, ...), so
  apps that skip the nil check do not crash. `performWithItems:` calls exactly one delegate method; `didShare`
  only after the save panel returned a destination and the bytes were written.
- **Traps** (`T0 UNSUPPORTED <launch> <what>`): `print_preview`, `print_eps`, `print_spool` (a printer exists
  but there is no spooler), `print_panel_accessory`, `print_font` (non-standard font), `print_glyph` (outside
  WinAnsi), `share_picker`.

## Grader

`profile::extract` reads classic-xref PDFs with unfiltered content streams and simple WinAnsi fonts; it records
page media boxes, fill/stroke counts and text runs whose origin is inside the rectangular clip. `grade` requires
the same page count, media boxes within 0.5 pt, and the same text runs in order with origins within 2 pt. Paint
counts are reported, not graded. Flate streams, xref streams, CID/Type0 fonts, ToUnicode maps, XObjects, shadings
and inline images report `Unsupported` (grade exit 2, BLOCKED), never a guess. Mac-produced PDFs use most of those,
so grading a Mac capture needs U17-1.

## Evidence

Host results on Linux x86-64 with rustc 1.99.1, qpdf 12.4.2 and poppler 26.11.0. `check.sh` passed:

- 14 replay tests. The receipt (468 x 1200 pt) prints to two Letter pages, byte-identical on reprint, and grades
  PASS against `tests/receipt.profile` (sha256 `d451ef2d1a70f962a4f3174b3ed9abe7f4e6acc9463315e7130989ee8b8e2d72`). Flipped, self-paginating, Fit/Auto/Clip and landscape cases check exact
  positions. Spool without printers returns `NoPrinter` and writes nothing.
- Negative controls: an A4 print, a missing page, text moved by 2.5 pt and an edited string all diverge; 1.5 pt
  does not. Truncated and bit-flipped PDFs never panic the grader. `check.sh` deletes the single `U17-GUARD` line
  and requires the delegate's independent check to stop with `T0 PANIC share_false_success
  com.apple.share.Mail.compose`.
- Independent readers: `qpdf --check` on the receipt and note PDFs; `pdftotext` finds items 1-25 on page 1 and
  26-50 on page 2; `pdfinfo` reports 2 Letter pages.

**Not done**: no guest run and no Mac capture, so the positive gate ("matches the Mac's PDF within tolerance")
is **BLOCKED**, not passed.

## Stubs

- U08 panel service and file access: `Host::save_panel`, `read_file`, `write_file` in `tests/replay.rs`.
- Print panel (no printers, Save as PDF or Cancel): `Host::print_panel` in `tests/replay.rs`.
- U01 `NSView` / graphics context: the `View` trait and `Ctx`; an Objective-C adapter comes with U01.
- T0 sink: `Host::unsupported` panics with the T0 line in tests.

## Unknowns

- Whether the Mac centres a short last page or top-aligns it (here: top-aligned); Auto page order across
  columns; the exact default margins on current macOS.
- Whether `sharingServiceNamed:` returns nil or an unavailable service for Apple names on a Mac without that
  service (here: an unavailable service).
- The Mac embeds system fonts; here `.AppleSystemUIFont`, `HelveticaNeue`, `LucidaGrande` and `SFPro-Regular`
  become Helvetica. Text content and origins are kept; widths differ.
- `Ctx::show_text` takes a baseline origin; `NSString drawAtPoint:` line-box placement belongs to the text ticket.
