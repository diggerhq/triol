# AppKit bindings against the graphics and text builds

This host diagnostic reuses the [414 AppKit objects](README.md) and
[graphics and text images](engines.md). Use the same LLVM 21.1.8 tools,
pinned source directory and verified arm64 Ghostty slice. From
`research/cocotron-appkit`, with fresh scratch directories, run

```sh
git init "$scratch/metal"
git -C "$scratch/metal" fetch --depth 1 https://github.com/darlinghq/darling-metal.git 2cf8e37c102acc60fa6038be4f097b6048dbbf64
git -C "$scratch/metal" checkout --detach FETCH_HEAD
python3 -IB link/appkit.py "$scratch/src" "$scratch/metal" "$scratch/work" \
  "$scratch/engines" "$thin" "$scratch/relink" --jobs 8
python3 -IB link/test_appkit.py
```

Only the public headers of darling-metal (MPL-2.0, see individual notices)
are used. The script checks the Metal and libc++ revisions against Darling's
gitlinks. CoreAutoLayout includes Cocotron's Kiwi solver. Keep the
mixed-license sources and all outputs outside Git and the guest store.

The four new builds follow the pinned CMake source lists. UIFoundation
omits forwarding units, UIFoundation.m, NSATSTypesetter and
NSCollectionViewFlowLayout because they contain stub implementations.
QuartzCore uses Objective-C units only and skips CAPrivateFailLoud,
CAPrivateNames, CAWindowServer and CADisplayMode. No Metal implementation
or display backend is included. CoreAutoLayout includes its Objective-C++
and C++ engine units. CollectionViewCore contributes one unit.

| AppKit dependency | Strong bindings | Link kind |
|---|---:|---|
| UIFoundation | 57 | re-export |
| CoreAutoLayout | 19 | re-export |
| CollectionViewCore | 0 | re-export |
| QuartzCore | 7 | load |
| CoreGraphics | 325 | load |
| CoreText | 57 | load |
| Onyx2D | 24 | load |

All five strict attempts must fail with undefined symbols. Each subsequent
diagnostic link uses dynamic lookup. AppKit first fails at `_objc_msgSend`
from `-[NSPersistentDocument init]` in this configuration. The link inputs
exclude libobjc, Foundation, CoreFoundation and libSystem. The first failure
says nothing about whether those runtime providers export a particular name.

Of 1,100 chained imports, 489 bind to specific libraries, up from 40 in
the baseline. 611 remain flat, including one weak `__LSOpenFileOnHost`.
The four dependencies have unresolved imports of their own. CoreAutoLayout
has 72 flat and 312 weak-lookup imports, CollectionViewCore 17 flat,
UIFoundation 153 flat and QuartzCore 287 flat.

AppKit keeps all 5,444 direct exports including `_NSApplicationMain` and
`_NSBeep`. The script checks those two separately from Ghostty's ordinal 8
demand. Ghostty has 84 direct matches and two keys re-exported from
UIFoundation. Six optional names remain absent. This does not verify
framework behavior, app startup or drawing.

The output directory contains strict linker logs (`.errors`), export
lists, remaining `.flat` names, the full `AppKit.bindings` table and
`AppKit.inputs`, an ld64.lld response file with the objects and providers.
To reproduce the strict failure, or add final runtime libraries from the
[open-source SDK layout](README.md) before `-o`, run

```sh
ld64.lld -arch arm64 -platform_version macos 11 11 -dylib -fixup_chains \
  -no_uuid -adhoc_codesign -compatibility_version 45 -current_version 1499.11 \
  -install_name /System/Library/Frameworks/AppKit.framework/Versions/C/AppKit \
  @"$scratch/relink/AppKit.inputs" -o "$scratch/relink/AppKit.strict"
```

## Swift application entry

The [Swift overlay](overlay/README.md) accepts either the original AppKit
directory or this larger relink. It forwards to two C functions exported
by both. With Swift 6.4.2, LLVM 21.1.8 and qemu-aarch64 on PATH, run

```sh
python3 -IB link/overlay/check.py "$scratch/relink" "$scratch/swift-overlay" --thin "$thin" --arm64
```

The reference relink produced AppKit 413b74b7. Both AppKit variants gave
the same overlay 7267d6a1. The recording test supplies its own call targets
to isolate forwarding from the unresolved framework dependencies.

## Optional ImageIO relink

Add `--imageio` to the appkit.py command above with a fresh output
directory. The unchanged Ghostty slice has no direct ImageIO imports.
AppKit's NSBitmapImageRep and QuartzCore's CAKeyedCoding are consumers.
The host experiment adds ten strong bindings in AppKit and five in
QuartzCore. AppKit still exports 5,444 names with 499 named bindings
and 601 flat imports. QuartzCore has 282 flat imports. These counts
exclude the final Objective-C, Foundation and system providers.

The probe compiles seven ImageIO units and six hidden texture decoder
units from the pinned Darling checkout. The native profile excludes the
optional ELF backend loader in a scratch copy. Both upstream availability
checks remain. HEIC and AVIF are unavailable. The final export list is
restricted to the ten names requested by AppKit. The probe checks that
three unrelated private placeholders were stripped. No framework is
installed and no image decoding or application launch is claimed.

Two LLVM 21.1.8 runs produced identical ImageIO 3e0442e4, QuartzCore
1f562840 and AppKit 039da48d. ImageIO binds 26 names to Onyx2D and
has 50 flat imports. To repeat the strict failure, use the same scratch
paths as the build. To test additional runtime libraries, append the
provider paths before the output option.

```sh
ld64.lld -arch arm64 -platform_version macos 11 11 -dylib -fixup_chains \
  -no_uuid -adhoc_codesign -compatibility_version 1 -current_version 1 \
  -install_name /System/Library/Frameworks/ImageIO.framework/Versions/A/ImageIO \
  @"$scratch/relink/ImageIO.inputs" -o "$scratch/relink/ImageIO.strict"
```

The same directory contains QuartzCore.inputs and AppKit.inputs. A
successful link against a diagnostic dependency still needs that dependency
rebuilt strictly before any guest trial. ImageIOASTC.m is GPL-3.0-or-later
and the texture decoder C sources are GPL-3.0-only. See upstream notices
for the other units. Keep all inputs and outputs in scratch.

## QuartzCore with Metal enabled

Start from the --imageio output above as "$scratch/relink". Use headers
from the pinned darling-metal private tree and its Indium submodule
(27ca5c6c, see LICENSE), plus Khronos Vulkan-Headers v1.4.321
(Apache-2.0 or MIT, see LICENSE.md). Only the seven additional Cocotron
QuartzCore units are compiled (see individual notices including GPL-3.0-or-later).
All inputs and outputs stay in scratch.

```sh
git -C "$scratch/metal" -c submodule.deps/indium.url=https://github.com/darlinghq/indium.git \
  submodule update --init --depth 1 deps/indium
git clone --depth 1 --branch v1.4.321 https://github.com/KhronosGroup/Vulkan-Headers.git "$scratch/vk"
python3 -IB link/metal_layer.py "$scratch/src" "$scratch/metal" "$scratch/vk" \
  "$scratch/relink" "$thin" "$scratch/quartz-metal"
```

Ghostty's arm64 slice requires eight names at ordinal 21. The baseline
lacks the CAMetalLayer class. It also imports 82 GL, 18 CGL and 18
IOSurface names. Adding the six Objective-C++ units with Metal enabled
and the C++ scheduler covers all eight names, preserving every original
export. Omitting CAMetalLayer.mm.o restores the unresolved class.

With only the same four providers, flat imports rise from 282 to 478
(one removed, 197 added). These include MTLCreateSystemDefaultDevice,
MTLResidencySetDescriptor and 74 Indium names, 31 of them DynamicVK.
The optional zero-copy probe in CAMetalZeroCopyEGL.mm attempts to load
/usr/lib/native/libEGL.dylib at runtime. Static linking cannot verify
that path. QuartzCore.inputs records the arguments for follow-up links.

This is a host diagnostic using dynamic lookup. Keep it out of the guest.
Neither a Metal device nor a rendered frame was tested.
