# Laying out the corpus with Apple CoreText

The positive gate in the brief is a Mac-built tool that lays out the corpus with
the same open fonts and matches Tirol within 1/64 pt. On a Mac with Xcode command
line tools:

```sh
cd frameworks/CoreText
python3 -I -B tests/fetch_fonts.py "$TMPDIR/ct-cache" "$TMPDIR/ct-fonts"
clang -std=c11 -O1 -o "$TMPDIR/ct_dump_mac" tests/ct_dump.c -framework CoreText -framework CoreFoundation -framework CoreGraphics
"$TMPDIR/ct_dump_mac" tests/corpus/corpus.txt "$TMPDIR/ct-fonts" > mac.json
```

Then, on Linux, grade Tirol against it: `python3 -I -B tests/compare.py mac.json observed.json`
(`observed.json` is what `check.sh` writes to `$TMPDIR/tirol-coretext/`).
The fonts are registered per process, so nothing is installed system-wide.
Not yet run: no Mac in this lane.
