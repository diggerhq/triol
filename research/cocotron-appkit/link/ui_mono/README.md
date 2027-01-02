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

## Standalone guest font check

Run from this directory with the #878 commit available locally, DejaVu
2.37 from Debian and a release tstart from #884 (ecf71054). Use fresh
output directories outside the checkout. Keep the generated kernel and
fonts local. No font data is tracked.

```sh
tmp=$(mktemp -d)
python3 -IB fonts.py "$tmp/tree" /usr/share/fonts/truetype/dejavu
bash guest.sh "$tmp/tree" "$tmp/out" /path/to/tstart
```

The private guest tree uses #878 (9fa68f44) with sample files, worker,
CPU frames, display and display input. It does not include other kernel
changes. Four SHA-256 checked fonts plus sample/message take 4,194
512-byte blocks. The default display pool has 4,096. This test doubles
the pool in the private tree while retaining the 4,096-block per-file
limit. An 800 × 600 XRGB buffer needs 3,750 of the 3,998 remaining
blocks. This is a capacity calculation, not a live scanout test.

The signed fixture checks length and FNV-1a readback through absolute
paths on both slides before ordinary C05 startup checks. Exit codes
81–84 identify the failed font in regular, bold, mono, mono bold order.
The test covers initial file contents only. It neither enforces read-only
files nor tests FreeType in the guest.
