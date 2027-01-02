# Scroll view replay

Run the [routing recipe](../ui_routing/README.md) with `--scroll` and a
fresh output directory. It includes keyboard and editor checks. The
independent ARM64 consumer imports all eight names measured in Ghostty.
It also needs the ScrollViewReader metadata accessor to erase a reader
metatype. That ninth support export is checked separately and contributes
nothing to coverage. The combined image supplies 505/654 strong and
four weak names. It has 359 strong imports, 527 bind sites and 2,832
rebases. The editor-only check still passes at 497 strong names.

Keep the rendered node alive and fit it once before calling scrollTo.
Fit it again to see the new offset. Target bounds follow stack, padding,
frame and offset placement, including views without visible leaves.
Each viewport measures its content without a constraint on scrolling
axes and adds a rectangular clip in leaf coordinates. The first matching
viewport and first matching target win. Nested scroll content is local
to its own viewport. Indicators are stored but not painted. The tests
cover placement and visible pixels, not hit routing, wheel physics,
private graph ABI or automatic invalidation.

For the separate signed probe run the [keyboard replay](../ui_keyboard/README.md)
with `--scroll`. It uses the same pinned typed provider. The client
builds a 128 by 128 bitmap from two actual labels and crops a 64-point
viewport. Lowercase q reveals the second row using Offset.swift. Uppercase
Q, x and first-responder loss preserve the first row. Both layouts passed
all four cases at 8,177 pages and exit 37. The independent references are
the original whole-screen single-label captures from before scrolling.
Each QMP capture is from a separate shutdown. The guest exercises the
shared offset calculation and typed bitmap path only.

In a separate host-only check, adding this graph and the #743 overlay
to the #705 Metal closure gave 120 images and 117,100,800 input bytes.
Both tplan and signature-verifying tstart stopped at UserNotifications
on both layouts. No diagnostic framework or Ghostty was staged.
