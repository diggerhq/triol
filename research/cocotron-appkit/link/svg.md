# Static SVG for AppKit on the host

Use the [baseline AppKit build](README.md), its pinned sources and LLVM
21.1.8. The host pixel test also needs a native C compiler and libm.
Use trusted scratch inputs only. No upstream sources or output binaries
belong in the repository or the guest.

```sh
git init "$scratch/nano"
git -C "$scratch/nano" fetch --depth 1 https://github.com/memononen/nanosvg.git 239e102ec2c691f2902e20ace2ed36ee4a35cfe6
git -C "$scratch/nano" checkout --detach FETCH_HEAD
python3 -IB link/svg.py "$scratch/src" "$scratch/work" "$scratch/nano" "$scratch/svg"
```

The script uses Darling 2e20fd3d CoreSVG and its native SVG interface
(GPL-3.0-only) in scratch. It keeps document lifetime, drawing and pixel
ownership, removes optional gamut and layer queries and replaces the ELF
loader with direct calls to the original adapter in svg_pixels.c. The adapter
uses NanoSVG by Mikko Mononen (zlib license, see LICENSE.txt and header
notices). No distribution or license clearance is implied.

The native C test checks 32 pixels at 2x scale, including transparent pixels
and premultiplied orange (127,63,0,127). It rejects a short buffer, invalid
input and a nonuniform scale. This is a trusted static shape experiment.
NanoSVG supports only part of SVG and can ignore unsupported elements.
Inputs are limited to 1 MiB, output to 8192 per side before pixel allocation. No general parsing
safety, color management or guest drawing claim is made.

The separate ARM64 Mach-O measurement exports only the five requested
symbols. Dead stripping drops the file reader. CoreSVG ce486b8f still needs
47 imports, including CoreGraphics and CoreFoundation. The isolated AppKit
relink 11e5bf40 keeps 5,444 exports and 1,055 flat imports. Both builds use
dynamic lookup after confirming strict failure. To repeat with runtime
providers, use the object paths in CoreSVG.inputs with the same install
name, both versions 1, `-dead_strip -exported_symbols_list "$scratch/svg/api"`
and append CoreGraphics, CoreFoundation and libSystem without dynamic lookup.
