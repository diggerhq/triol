# U01 · AppKit core replay

Run `frameworks/AppKit/core/check.sh` from the repository root on Linux with
Clang and GNU libobjc.so.4 (Debian packages clang and libobjc4). The script
compiles an arm64 Mach-O object against test declarations, then builds and
executes the host tests. It never links the object into a guest.

The synthetic fixture in tests/replay.m paints A behind B with a layer-backed C
inside B. tests/input.tsv columns are version (0), event (1 left down, 10 key
down), screen x and y. Keys carry no payload. Points use a bottom-left origin
and half-open rectangles. tests/expected.txt contains eight top-first pixel
rows and the ordered responder calls. The first click at (5,3) reaches C in
window coordinates (2,2). Reversing the search in a temporary build delivers
it to A at (5,3), even though the initial pixels still match. The oracle is
hand-authored. No Mac or guest result is implied.

## Port boundary

Core.m uses manual reference counting on a single UI thread. The shared
application retains ordered windows. Parents retain children. Responder links
are borrowed, so custom responders must outlive links to them. A draw pass
clips and coalesces damage, clears the affected screen region, then repaints
back to front. U01Begin supplies a local drawing port clipped in screen space,
optionally with a view as backing-store identity. U01End composites that
surface. This covers one display, buffered borderless or titled content
(without chrome), up to 32 windows and 32 immediate children per view.
Sheet attachment is a private synchronous operation. No CALayer API, window
closing, text input, decorations, general transforms or animations.

tests/Foundation and tests/root.m stand in for Foundation on the host.
tests/ports.m supplies the event pump, compositor, screen, cursor, character
raster, one scratch layer and fatal diagnostic sink. The host prints launch
zero and exits 77. Guest forwarding of unknown selectors through
doesNotRecognizeSelector: and the kernel trap still need real runtime support.
No third-party source or artwork is included.

## First missing interface

From the repository root without test headers, run

```sh
printf '#import "Core.h"\n' | clang -x objective-c -Iframeworks/AppKit/core -fsyntax-only -
```

At a75e630 this fails at Core.h line 1, missing Foundation/Foundation.h.
After N01 and Foundation integration, bind the private ports to N03, Q01 and
X02 and route U01Unsupported through the guest before independent replay.
Do not link duplicate AppKit class definitions alongside Cocotron.
