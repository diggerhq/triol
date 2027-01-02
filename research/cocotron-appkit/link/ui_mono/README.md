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
limit. The signed fixture writes an 800 × 600 XRGB file using 3,750
blocks, fills the remaining 248 blocks in another file and requires
ENOSPC on the next byte. At capacity it checks all four fonts by
length and FNV-1a through their absolute paths and compares every
pixel in the open file. After closing the frame it requires EFBIG for
a write at the per-file limit while space is available.

With the 248 blocks still allocated, the standard xrgb.c presenter
writes the pattern to a fresh unlinked VFS file. The peer copies its
contents into a separate display allocation through peer.rs snapshot.
The fixture rechecks the fonts after commit. The host checks the whole
output fingerprint on both slides. For scale 2 the pattern starts at
(64, 48) and clips at the screen edge. Each pixel inside has BGRA
bytes (x XOR y, y, x, 255) using local coordinates modulo 256.
The remaining pixels have BGRA bytes (54, 43, 29, 255).

Exit codes 81–84 identify a failed font in regular, bold, mono,
mono bold order. The test does not enforce read-only font files or
exercise FreeType in the guest.
