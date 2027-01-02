# Hello, Tirol

[Q03-2](../../first-wave/next/Q03-2.md) claimed on `worker/Q03-2` for the
Linux host golden only. Merge waits for Q01 and Q03. No guest or Mac verdict.

Run `qa/hello-tirol-text/check.sh` from the repository root. On Debian trixie
install build-essential, git, curl, ca-certificates, pkg-config, python3-pil,
libharfbuzz-dev, libfreetype-dev, libicu-dev, libfontconfig-dev and libcairo2-dev.
The script fetches missing pinned Git objects from origin, extracts both source
trees in a temporary directory and verifies the Debian DejaVu 2.37-8 archive
and both TTF hashes before use. It never updates the fixtures.

## What is frozen

The PNG is Q03 CTLineDraw output on a Q01 640×160 premultiplied RGBA8 context,
black on white. The input is “Hello, Tirol” at 48 pt (one pixel per point).
The JSON rows are [glyph ID, x, y] in points relative to (48, 64), y up from
the lower left. PNG row zero is the top. The frozen check requires exact
decoded bytes and exact layout. The 2048 units/em scale gives exactly
representable binary fractions. The raw RGBA SHA-256 is
`6fb1efccaa711781aaa4591d7c0621ae4342fb0a2f04144591f4405dbecaa26f`.

The separate host process shapes UTF-8 directly with HarfBuzz on a FreeType
face and fills unhinted glyph paths in Cairo. The libraries are shared with
Q03 for font access and shaping. No Tirol code or observed glyphs enter that
process. Its output lives only in the temporary directory. Require identical
PostScript name, IDs and positions, then at most 16/255 absolute error per
channel at every pixel (one Q01 vertical coverage sample for differing curve
flattening and antialiasing). No alignment search or excluded edge pixels.

## Evidence and limits

Linux x86-64, Clang 21, HarfBuzz 14.5.1, FreeType 2.15, ICU 78.3, Cairo 1.18.6.
All 12 glyphs matched, peak error 10/255. Each fault reached 255/255.

- Turning off kern at the HarfBuzz call moved the i from 180.0234375 to 181.5
  and failed positions and pixels. Q03's kern attribute adds tracking.
- Raising the drawing origin by one pixel failed pixels alone.
- Registering only Serif while requesting Sans failed font, positions and
  pixels. The glyph IDs alone would miss this substitution.

Q01 lacks CGContextGetTextMatrix and CGContextGetTextPosition. To reproduce,
remove `-include tests/getters.h` from the build and compile ct_font.c and
ct_line.c against Q01. The getters are undeclared and return structs.
The test supplies identity and a fixed origin for one context. Q01's
CGContextSetTextPosition traps. The build also uses Q01's CFBase typedefs
and Q03's test CoreFoundation implementation pending R03/N02. Host ICU
stands in for R04 and host font libraries for I01. No recording CG stub.

Original harness and generated fixtures under the repository license.
DejaVu fonts retain the Bitstream Vera license with public-domain DejaVu
changes (see the Debian package copyright file). Host dependencies and font
files are neither vendored nor shipped.
