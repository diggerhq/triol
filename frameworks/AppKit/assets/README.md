# U12 asset catalogs and compiled resources

`tassets` reads what Xcode compiles into an app bundle for images, colours and strings:

- **Assets.car**: BOM store (big-endian block index, named vars, B-trees) holding little-endian CAR blocks `CARHEADER`, `KEYFORMAT`, `FACETKEYS`, `RENDITIONS` and `APPEARANCEKEYS`. `ta_image_named` and `ta_color_named` resolve a facet name to renditions and pick one by appearance (with a fallback chain ending at the unspecified/light rendition), idiom, gamut and scale. Images: one-part `ARGB` renditions, uncompressed `CELM` payloads, optional bytes-per-row TLV (1007), returned as premultiplied BGRA. Colours: `COLR` payloads with colour space id and f64 components.
- **.strings** as binary plist, XML plist (both via N05) or old-style text in UTF-8 or UTF-16 with a BOM. **.stringsdict** plural rules, where its keys take precedence over the `.strings` table. `.xcstrings` is a build input that Xcode compiles to these two outputs, so the runtime reads those.

Unimplemented paths call the unsupported hook with a serial-contract token (`car_compress_<n>`, `car_pixfmt_<hex>`, `car_layout_<n>`, `car_bitmaps_<n>`, `strings_multi_arg`, `strings_value_type`, `strings_format_spec`, `plural_lang`, `strings_nextstep_octal`, ...). The guest build installs a hook that raises `T0 UNSUPPORTED`.

## Check

```sh
git fetch origin worker/N05            # until N05 (#248) merges, or set N05_DIR
frameworks/AppKit/assets/check.sh
CFLAGS='-fsanitize=address,undefined -fno-sanitize-recover=all -no-pie' frameworks/AppKit/assets/check.sh
```

`tests/mkcar.py` writes an original synthetic catalog, damaged catalogs and string tables into a temp dir together with `vectors.json`; the committed `tests/vectors.json` must match (machine-readable test vector). `tests/test.c` grades every lookup against hand-written expectations.

Negative controls, run through the same grader and required to fail:

- an appearance-blind lookup (dark mode answered with the light rendition): 8 mismatches caught;
- one wrong pixel byte in every Badge image: 8 caught;
- every truncation and every single-byte flip of the catalog (ASan/UBSan clean), a cyclic tree and an out-of-range block: rejected as corrupt;
- malformed string tables: rejected.

## Limits

Synthetic catalogs prove self-consistency with the recorded format facts only. Matching a Mac-built Assets.car pixel for pixel is BLOCKED on reference captures (coordinator, Modal tirol-reference), and the guest run is BLOCKED on the AppKit/U10 integration. Compressed renditions (lzfse, lzvn, zip, palette, deepmap, ASTC, JPEG/HEIF), multi-part layouts, vector/PDF/SVG, packed atlases, named data and symbol sets trap as unsupported.
