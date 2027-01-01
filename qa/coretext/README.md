# Q03-1 · CoreText shaping on Linux

Run `qa/coretext/check.sh` from the repository root. Debian dependencies are
build-essential, git, dpkg, python3, ca-certificates, pkg-config, libharfbuzz-dev,
libharfbuzz-bin, libfreetype-dev and libicu-dev. The check downloads the
SHA-256 pinned fonts in fonts.json and, if absent locally, the Q03 #263
commit named in check.sh. All builds and downloads use a temporary directory.

The check builds Q03's CTLine/CTRun dumper with its CF and CG test stubs,
host HarfBuzz, FreeType and ICU. Only the registered test fonts are visible.
It compares against frozen hb-shape output and requires a fresh independent
hb-shape run to agree too. A library upgrade can cause reference drift.
To inspect it, run `cd qa/coretext && python3 -I -B verify.py --reference > /tmp/new.json && diff -u golden.json /tmp/new.json`.
Review changes before updating any reference. The original capture used
HarfBuzz 14.5.1, language en and character clusters (level 2).

Each line uses its font's units per em as the point size so advance pairs
are exact design units. The reference converts code point clusters to absolute
UTF-16 indices (idx). The rocket after the joined emoji starts at index 5.
For bidi, the reference shapes three manually specified spans in visual
order. CTLine receives the entire string with no run boundaries supplied.
The Latin ffi ligature spans indices 4–6. A second build wraps hb_shape
to disable kern. It must match the independent kern=0 result and fail the
original Latin advance comparison.

This covers host shaping only. No Apple, guest, rendering or fallback parity
claim. The DejaVu Sans package carries the Bitstream Vera terms and public
domain additions. Noto faces use OFL-1.1. No fonts are redistributed.
