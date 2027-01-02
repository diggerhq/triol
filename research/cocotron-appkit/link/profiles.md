# Named ICC profiles for Onyx2D

Run [the Onyx2D build](onyx.md) first. With the same LLVM 21.1.8 tools
and fresh scratch output, run from research/cocotron-appkit.

```sh
python3 -IB link/profiles.py "$scratch/src/darling" "$scratch/onyx" "$scratch/profiles"
```

This isolates four strong imports from the original 345. Onyx2D keeps
1,562 exports and 341 flat imports, including the weak vchroot lookup.
The standalone ColorSync subset exports two generic profile names and
the creation and data-copy functions. Its 20 unresolved imports are
recorded in ColorSync.flat. The two diagnostic hashes start with
6617425f (Onyx2D) and fcb000e7 (ColorSync). Onyx2D still fails strict
linking. These counts exclude the separate font experiments.

To also attempt a strict ColorSync link, append
`--sdk "$sdk"` with the real I02 CoreFoundation and
libSystem.B.dylib files in their library tree. This checks for 15 and 5
strong imports respectively and uses the result for the Onyx2D relink.
Never stage the diagnostic images in the guest.

The scratch build uses Darling at the revision in pins.json, under
src/frameworks/ColorSync (GPL-3.0-or-later, see individual notices).
It compiles the profile implementation, ICC builder and parser. Only
the pinned string declarations from ColorSync.c enter the build. Its
placeholder functions and constructor are excluded. The parser emits
deprecated CommonCrypto warnings for code removed by dead stripping.
No upstream files or binaries are included in the repository.

For an independent native check of the RGB and gray profile data, run
from that upstream directory with OpenSSL development headers installed.

```sh
cc -I src -I tests/host tests/ICCBuilderTest.c src/ICCBuilder.c src/ICCProfile.c -lcrypto -lm -o "$scratch/ICCBuilderTest"
"$scratch/ICCBuilderTest"
```

This tests ICC data on the host. It does not exercise a guest display.

## CoreGraphics profile type

Add `--graphics "$scratch/graphics"` using the original 79 objects from
[the graphics probe](graphics.md). This first links CoreGraphics with
the four-export ColorSync subset and then exposes the existing
`ColorSyncProfileGetTypeID` implementation as a fifth export. The same
objects are used in both runs. The checker requires the profile data
call to stay bound and only the type ID to move from flat lookup to
ColorSync. Onyx2D still requests the original four names.

With only ColorSync supplied, the CoreGraphics diagnostic retains 1,567
exports and goes from 704 to 703 flat imports. With `--sdk` the five-export
ColorSync library must also link strictly. CoreGraphics remains a host
diagnostic in both modes.
