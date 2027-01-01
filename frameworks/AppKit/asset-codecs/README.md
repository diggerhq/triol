# U12-1 asset catalog payload codecs

Pure C11 decoders for the compiled-asset payloads U12 (`frameworks/AppKit/assets/`) reads. Original code, Apache-2.0, no imported source. API in `codecs.h`; every decoder writes at most `cap` bytes and returns `TC_OK` or a named error (`tc_strerror`), never partial data.

| Payload | Function | Status |
|---|---|---|
| LZFSE (`bvx2`, `bvxn`, `bvx-`, `bvx$`) | `tc_lzfse_decode` | Byte-exact against the upstream encoder. `bvx1` returns `unsupported` (the upstream encoder never emits it). |
| LZVN (raw stream) | `tc_lzvn_decode` | Byte-exact against the upstream encoder's LZVN blocks. |
| zip | `tc_zlib_decode`, `tc_inflate_raw` | RFC 1950/1951, byte-exact against Python's zlib. Which wrapper CAR uses is unknown, so both. |
| GA8, GA16, RGBW | `tc_pixels_rgba8`, `tc_pixels_rgba16` | Layouts are hypotheses (see `pixels.c`), pinned by original vectors only. |
| palette-img, deepmap2 | — | Not implemented: no layout can be pinned without Apple-compiled catalogs. Proposed child. |

## Check

```sh
frameworks/AppKit/asset-codecs/check.sh
CFLAGS='-fsanitize=address,undefined -fno-sanitize-recover=all -O1' frameworks/AppKit/asset-codecs/check.sh
```

Needs `cc`, `python3` and the upstream lzfse library as a test-time encoder: `apt-get install liblzfse-dev`, or `LZFSE_PREFIX=<dir with include/ and lib/>`. No network.

What it runs:

1. `tests/mkvectors.py` regenerates the pixel vectors (must equal the committed `tests/vectors.json`) and a zip corpus (7 inputs × 4 levels × 5 strategies × zlib/raw) into a temp dir.
2. `tests/test.c`: pixel vectors to RGBA8 and RGBA16, geometry negatives, zip round trips, every truncation and every bit flip of zlib streams up to 2 KiB, and 6 hand-made named zlib errors.
3. Negative control: the same test built with `-DTC_MUTANT_SWAP` (gray/alpha and red/blue swapped) must fail every pixel format.
4. `tests/roundtrip.c` linked against upstream `liblzfse`: a generated corpus (17 sizes from 0 to 1.1 MB × 7 kinds) encoded with `lzfse_encode_buffer` must decode byte-exact; single-block LZVN streams are also decoded raw. `--named` checks 12 structural damages give the expected named error. `--negative` tries every truncation and every single-bit flip of 25 streams.

## Limits

- LZFSE and LZVN carry no checksum. Every truncation is rejected, and structural damage gets a named error, but about 73% of single-bit flips inside the entropy-coded or literal payload decode to different bytes without error (`undetected_different_output` in `host.log`). No decoder can detect those; a consumer that needs integrity must check it above this layer.
- The FSE refill may reach before a stream's first byte (upstream streams rely on it); those bytes enter as zeros and the decoder rejects a stream that consumes them or leaves non-zero padding.
- Format facts are recalled, not read from upstream source; see `PROVENANCE.json` unknowns.
