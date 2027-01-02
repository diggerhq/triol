# Bitmap-backed CoreImage link experiment

With the pinned source tree and the 414-object AppKit baseline from the link
probe, run from research/cocotron-appkit with a new output directory.

```sh
python3 -IB link/ciimage.py "$src" "$base" "$work"
```

The script checks each source digest before selecting ranges in scratch.
It uses Darling's CoreImage declarations shared with QuartzCore. It keeps
CIColor conversion, CGImage-backed CIImage construction and extent, and
CIContext drawing into an existing CGContext. NSCIImageRep adds categories
to CIColor and CIImage and requests this context. NSGraphicsContext also
requests the context.

The variant omits forwarding, filter graphs, video and surface inputs, codecs
and computed images. The crop helper returns NULL when it would need the
graph renderer. In particular an integral crop crossing the bitmap boundary
can skip drawing. Unsupported selectors may raise exceptions.

The host diagnostic checks 12 exports and 40 unresolved imports in CoreImage,
including 30 CoreGraphics names. It checks that exactly three AppKit imports
move to CoreImage, that UIFoundation still provides 40, and that all other
bindings and AppKit exports agree with the baseline. Omitting CoreImage from
the AppKit link must fail the load-order check. Neither diagnostic is suitable
for guest use. No Objective-C methods or rendering are exercised.
