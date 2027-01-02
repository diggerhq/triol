# frameworks/ImageIO (Q04)

`CGImageSource` / `CGImageDestination` with Apple's ImageIO API shape, over open-source
codecs: PNG, JPEG, GIF, TIFF, BMP, ICO, ICNS and WebP, with EXIF/orientation metadata.
HEIC is deferred (patents) and traps as T0.

```sh
frameworks/ImageIO/check.sh            # everything below, then the mutants
frameworks/ImageIO/check.sh --no-mutants
```

Needs `cc`, `cmake`, `python3`, `git` and network for the pinned sources. Evidence lands
in `build/evidence/` (`imports.txt`, `grade-plain.json`, `grade-asan.json`, `mutants.txt`).

## Layout

| Path | What |
|---|---|
| `include/ImageIO/ImageIO.h` | public API (Apple names; property keys as an X-macro) |
| `src/source.c`, `src/dest.c` | `CGImageSource*`, `CGImageDestination*` |
| `src/{png,jpeg,gif,tiff,bmp,ico,icns,webp}.c` | one codec each: own container walk for status and properties, library for pixels |
| `src/exif.c` | bounds-checked TIFF/EXIF IFD reader and writer |
| `src/common.c` | bitmaps, orientation, downscale, T0 hook, HEIC detection |
| `import/` | I01 specs pinning each library, `lock.json` (tree sha256), `pending.json` (allowlist gaps) |
| `tools/fetch.py`, `tools/build-deps.sh`, `tools/build.sh` | fetch through I01, build libraries static, build the library + probe (plain, ASan/UBSan) |
| `tests/stub/` | stand-in CoreFoundation and CoreGraphics (`CGImage`) for host tests; see Stubs |
| `tests/gen.py`, `tests/gen_lossy.c` | fixture generators; `gen.py` is also the pixel reference |
| `tests/probe.c` | drives the API, prints JSON, dumps RGBA8 |
| `tests/grade.py`, `vectors/v0.json` | grader and the machine-readable vector (fixture sha256s, expected status/props/pixels) |
| `tests/mutants.py` | negative controls: one-line bugs the grader must catch |

## Behaviour

- Decoded images are 8-bit gray (`kCGImageAlphaNone`) or RGBA8 non-premultiplied
  (`kCGImageAlphaLast`, or `NoneSkipLast` when opaque), in stored orientation;
  thumbnails apply orientation only with `kCGImageSourceCreateThumbnailWithTransform`.
- A truncated image is never returned: status is `kCGImageStatusUnexpectedEOF` (-5)
  and `CGImageSourceCreateImageAtIndex` gives NULL. Complete leading frames of a truncated
  GIF/TIFF still decode.
- Writable: PNG, JPEG, GIF, TIFF, BMP. WebP, ICO, ICNS, HEIC writes are refused with
  T0 `imageio_write_<name>` / `imageio_heic`.
- Unimplemented paths call the T0 hook (default: `T0 UNSUPPORTED $TIROL_LAUNCH <what>` on
  stderr) and fail: `imageio_jpeg_cmyk`, `imageio_jpeg_12bit`, `imageio_jpeg_dnl`,
  `imageio_bigtiff`, `imageio_tiff_variant`, `imageio_icns_jpeg2000`, `imageio_heic`,
  `imageio_embedded_thumbnail`, `imageio_copy_metadata`, `imageio_auxiliary_data`,
  `imageio_dest_pixel_format`, `imageio_write_<name>`, `imageio_write_<name>_variant`.

## Stubs

- `tests/stub/` CoreFoundation: minimal CFType/CFData/CFString/CFNumber/CFDictionary/CFArray/CFURL with a live-object counter (leak check). Replace with the real CF framework.
- `tests/stub/` CoreGraphics: `CGColorSpace`, `CGDataProvider`, `CGImage` standing in for Q01 (`frameworks/CoreGraphics/2d/`, not on main). ImageIO only creates images from RGBA8/gray8 bitmaps and reads them back by data provider.
- libpng and libtiff come from `build/pending/` (same pinned revision, fetched by I01's own fetch) because the allowlist lacks `libpng-2.0` and `libtiff`; see `import/pending.json`.

## Not verified against a Mac

Every expected value in `vectors/v0.json` comes from how the fixture was built, not from a
Mac capture. Choices most likely to differ: alpha info of opaque images, GIF `HasAlpha`,
delay clamping and compositing, count/status for a PNG with a bad IDAT CRC (we report
InvalidData, count 0), status past the last index, BMP RLE unfilled pixels, 32-bit BI_RGB
alpha ignored, 16-bit BMP `Depth`, ICNS element order, write defaults (JPEG quality 0.75,
TIFF uncompressed, BMP V5 when alpha), JPEG/WebP tolerances.
