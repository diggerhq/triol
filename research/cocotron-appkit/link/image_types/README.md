# Seven WebKit image and type imports

Opt-in host comparison at WebKit 30ac25c3. No installed framework changes.
The new images supply seven names. Remote layer hosting remains unsupported.

## What changes

* WebPage.cpp:775 disables hardware decoding. WebProcessCocoa.mm:455 enables
  restricted decoding. Both expect OSStatus zero. The pinned CGImageSource.m
  returns success for both without changing dispatch. The replacement records
  atomic one-way process flags. Software mode excludes the HEIF factory.
  The pinned native.m already lacks the host loader, and the pinned Onyx2D
  codecs and ASTC implementation are CPU-only. HEIC and AVIF stay unavailable.
* Restricted mode selects only the built-in PNG, JPEG and GIF readers before
  probing a provider. This conservative Tirol subset is a design choice.
  No claim of matching Apple's private list or sandboxing the codecs.
  A per-request restriction cannot relax process policy. The existing
  CGImageSourceSetAllowableTypes filter intersects the subset. Clearing that
  filter cannot clear restricted mode. Incremental updates go through the
  factory. Existing source image, thumbnail, property and destination-copy
  calls check the policy again. A rejected copy marks the destination failed.
  Already running operations and direct Onyx2D calls are outside this scope.
  CopyTypeIdentifiers still enumerates installed codecs.
* WebIconUtilities.mm:136–142 requests the genuine IfAbsent and WithTransform
  keys. The pinned thumbnail code creates a scaled image from the full source
  and can apply reported orientation. It has no embedded thumbnail reader.
  The original URL open passes NULL, so some parsing can precede the thumbnail
  check. **For restricted icon loading**, run
  `python3 -IB icon.py "$WK" "$ICON"` and append
  `-ivfsoverlay "$ICON/overlay.json"` to the compile containing
  WebIconUtilities.mm with fresh object and dependency paths. The overlay
  forwards the same options at open. Generation tested, SDK compile pending.
* CocoaImage.mm:52 uses UTTypeImage in a MIME query. WebIconUtilities.mm:195–198
  distinguishes UTTypeImage and UTTypeMovie. The existing UTType.m constructor
  creates the two objects. Export them from UniformTypeIdentifiers. Real
  cross-type conformance and MIME lookup require LaunchServices data.
* LayerHostingContext.mm:74,78 passes "ignore" for kCAContextCIFilterBehavior.
  FilterKey.m contains just the pinned NSString definition from CAContext.m.
  Keep #791's local CAContext. It lacks setAllowsCGSConnections: and
  remoteContextWithOptions:. The key alone cannot make that path callable.

## Reproduce in scratch

Use LLVM 21.1.8 and Python 3 from this directory. SRC is the source root from
../../tools/fetch.sh, HEADERS the configured Darling MacOSX.sdk, SDK the strict
library root. PROVIDERS contains files or links named Onyx2D (4cb8146e),
CoreGraphics, CoreText, IOSurface and LaunchServices (use ut3's expanded
version for integration). IO is the imageio.py imageio object directory,
UT the uttype.py directory containing UTType.m.o and tags.m.o. QINPUTS is
a response file of absolute CPU QuartzCore object paths including the
single LayerHost.o built by #791 at 95fd559b. No other linker arguments.
Use fresh output paths. Never substitute diagnostic images.

```sh
python3 -IB check.py "$SRC" "$HEADERS" "$SDK" "$PROVIDERS" "$IO" "$UT" "$QINPUTS" "$OUT"
python3 -IB verify.py "$SRC" "$VERIFY"
clang $(gnustep-config --objc-flags) -UNDEBUG host.m -o "$OUT/host" $(gnustep-config --base-libs)
"$OUT/host"
```

Host GNUstep Base 1.29 with libobjc2 uses -fobjc-runtime=gnustep-2.0.
The host fixture instruments the readers, exercising the actual dispatch
with per-call and sticky settings, earlier sources and filter intersection.
verify.py runs the pinned geometry code for eight orientations and sizing,
then checks PNG and MP4 declarations in the generated registry.
Neither host test decodes guest pixels.

Both ARM64 clients linked strictly. Replacing all three providers with
the old images failed on exactly seven names. Individual substitutions
failed on exactly 4/2/1. Chained imports used ordinals 1/2/3 respectively.
All previous exports and imports survived. The local link measured

| Provider | Old | New |
| --- | --- | --- |
| ImageIO | 45, 120454d0 | 49, 786d010e |
| UniformTypeIdentifiers | 18, f3e6b515 | 20, c72d43c7 |
| QuartzCore with #791 | 641, 8de83cc5 | 642, af278e6e |

Compare QuartzCore.old to the SDK build before adoption. If its dependency
order differs, use the original SDK link command and append FilterKey.m.o,
requiring exactly the one added export. Preserve the existing install IDs.
Use only one image per ID. Replace the three inputs in place in a scratch
manifest with the .new files. For the signed two-layout runner use client
(ddb04901, expected exit 37) and separately registry (58a1e3fd, same exit)
with VERIFY/launchservices.db mounted read-only at /private/var/db/launchservices.db.
Client tests include a rotated 2×1 TIFF before restriction, denied BMP
including prior sources and copy finalization, and a scaled PNG after
restriction. Signed execution and WebKit launch remain unverified.

Sources and individual notices follow ../../pins.json, ../../PROVENANCE.json
and ../appkit.md. Darling 2e20fd3d, Cocotron 28b9a60d and darling-webkit
30ac25c3 stay in scratch. The object hashes and export names track io_web
e7f41c30 and ut_web 37a24f73. No third-party binaries are included.
