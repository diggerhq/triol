# Monospaced view scope

On #889, the pinned Ghostty slice imports the modifier and opaque descriptor
in imports.txt from SwiftUI (ordinal 22). The nearest enabled flag applies
to each resolved font, including explicit Text font overrides. Disabling
the flag leaves an explicitly selected font design alone.

For the shared build add Monospaced.swift, include imports.txt in the
export set and add MonoDemand.swift to the ARM64 client. Apply text.patch
after ui_attributed/text.patch and render.patch to a private copy of
ui_image/TextPlane.swift. Run patch with -p1 -F0 from the directory
containing both private files. Keep the original source hashes unchanged.

Run from research/cocotron-appkit with the ui_transition environment and
DejaVu Sans and Sans Mono regular and bold installed on Linux.

```sh
python3 -IB link/ui_mono/check.py "$THIN" "$COLOR" "$NUMERIC/linux"
```

The isolated ARM64 objects check symbol demand, supply and omission only.
The Linux test exercises the transition stack with FreeType. Guest raster
use needs real fonts at /sample/mono.ttf and /sample/mono-bold.ttf.
Missing files fail rendering. No guest pixels or system ABI layout verified.
