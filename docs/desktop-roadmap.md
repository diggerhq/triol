# Desktop roadmap

What stands between Tirol today and an unmodified Mac GUI app drawing on screen: the desktop layers, the open-source code each one can start from, the tickets that already cover it, the gaps, and a proposed order.

Written 2027-01-01 against `main` at 2b1acb1. It summarizes, and does not replace, [plan/v2/PLAN.md](../plan/v2/PLAN.md) (architecture, gates G7–G12), [plan/v2/prior-art.md](../plan/v2/prior-art.md) (licenses verified at source) and [planning/tasks.json](../planning/tasks.json) (the live tickets).

**Licence rule.** Any open-source licence may be reused (decision of 2027-01-01, [licensing-options.md](../plan/v2/licensing-options.md)). Apple proprietary code, binaries, frameworks, fonts, artwork and the macOS look stay out. Tirol's own code stays Apache-2.0; imports keep their licence, one component per dylib.

## Demand data: E04 pending

E04 (rank API demand, `research/v2-demand`) is not on `main` yet, so the **E04 rank** columns below say *pending E04*. Until it lands, the only measured signal is E01's frozen corpus ([research/v2-targets](../research/v2-targets/README.md), merged in #105): 27 GUI app bundles (G9-eligible) and 7 CLIs, each with per-framework import counts. The **Apps** column is how many of the 27 GUI apps link that framework; **Imports** is the sum of imported symbols from it across those apps. This is framework-level only; E04 replaces it with symbol-level ranks per layer ticket. Reproduce with `python3` over `research/v2-targets/inventory/*.json`.

Corpus facts that shape the order:

| Fact (27 GUI apps) | Count |
|---|---|
| Link AppKit, Foundation, CoreFoundation, libobjc, Security | 27 |
| Link CoreGraphics | 25 |
| Link the Swift runtime | 22 |
| Import SwiftUI | 18 |
| Menu-bar agents (`LSUIElement`), no Dock icon | 14 |
| Link Carbon (hotkeys, input sources) | 19 |
| Link ApplicationServices (accessibility client, CGEvent) | 22 |
| Link WebKit (most via Sparkle's updater) / import WKWebView outside Sparkle | 24 / 13 |
| Link QuartzCore | 16 |
| Link Metal / ship a `.metallib` | 5 / 1 (iTerm2) |
| Main nib / main storyboard declared in Info.plist | 11 / 6 |
| Ship XPC services (mostly Sparkle) | 17 |
| App Sandbox entitlement | 10 |
| Developer ID signed | 26 |

## Layers

Status as of 2b1acb1: V01 boot screen merged (#52); X01 compositor has an open PR (#68); E01 merged (#105). Every other ticket below is waiting on predecessors or opt-in (`python3 dispatch.py status` on the coordinator's state).

### 1. Window server and compositor

A Wayland compositor inside the guest, scanning out through virtio-gpu, with a small Tirol protocol for macOS window semantics (levels, global menu bar, sheets, window ids for `CGWindowList`).

| Source | Licence | Use |
|---|---|---|
| [Smithay](https://github.com/Smithay/smithay) | MIT | Compositor toolkit in Rust (X01) |
| [wlroots](https://gitlab.freedesktop.org/wlroots/wlroots), Weston, cage | MIT | C alternative; Linux DRM/udev assumptions to strip |
| [libwayland, wayland-protocols](https://gitlab.freedesktop.org/wayland) | MIT | Protocol and client library (X02) |
| [pixman](https://gitlab.freedesktop.org/pixman/pixman) | MIT | CPU composition |
| [libxkbcommon](https://github.com/xkbcommon/libxkbcommon), [libinput](https://gitlab.freedesktop.org/libinput/libinput) | MIT (+HPND variants) | Keymaps, input (X04) |
| [Mesa](https://gitlab.freedesktop.org/mesa/mesa) virtio-gpu bits, [virglrenderer](https://gitlab.freedesktop.org/virgl/virglrenderer) | MIT | Reference for the kernel driver (M01) and host side |
| niri, mutter, KWin | GPL | Reference only; nothing needs them |

| Ticket | What | Needs | State |
|---|---|---|---|
| V01 | Boot screen on ramfb/virtio-gpu | A01 | merged |
| X01 | Guest compositor, CPU first | V01, F03 | PR #68 open |
| M01 | virtio-gpu kernel driver (2D scanout, Venus contexts, blobs) | F09, K02 | waiting |
| X02 | Wayland client for Mach-O + Tirol window protocol | X01, L05 | waiting |
| X03 | Tirol shell: menu bar host, launcher, switcher, file browser | X01 | waiting |
| X04 | Input and keyboard layouts | F09, X01 | waiting |
| X05, X06 | Seamless host windows; `CGDisplay`/`CGWindowList` | X01, Z03 / K07 | opt-in |

E04 rank: *pending E04*. E01: 14 of 27 apps live only in the menu bar (`NSStatusItem`), and the window managers (Rectangle, Amethyst, AeroSpace, AltTab) need `CGWindowList` (X06, opt-in) and cross-process accessibility.

### 2. CoreGraphics, CoreText, ImageIO

CG with Apple's struct layouts and constants over an open rasterizer; CoreText over HarfBuzz and FreeType with open fonts only.

| Source | Licence | Use |
|---|---|---|
| [Skia](https://skia.org), [tiny-skia](https://github.com/linebender/tiny-skia) | BSD-3 | Rasterizer under CGContext (Q01) |
| [Cairo](https://www.cairographics.org) | LGPL-2.1 or MPL-1.1 | Allowed; not needed if Skia fits |
| Cocotron Onyx2D ([darling-cocotron](https://github.com/darlinghq/darling-cocotron)) / GNUstep [opal](https://github.com/gnustep/libs-opal) | MIT / LGPL-2.1+ | References for CG semantics |
| [Little-CMS](https://github.com/mm2/Little-CMS) | MIT | CGColorSpace, ICC (Q02) |
| [HarfBuzz](https://github.com/harfbuzz/harfbuzz), [FreeType](https://freetype.org), fontconfig | MIT-Modern-Variant, FTL, HPND | Shaping, outlines, matching (Q03) |
| Noto, Inter, Liberation | OFL-1.1 | Shipped fonts; no Apple fonts |
| libpng, libjpeg-turbo, libtiff, giflib, libwebp, [lzfse](https://github.com/lzfse/lzfse) | permissive | ImageIO codecs (Q04); HEIC deferred |
| [pdfium](https://pdfium.googlesource.com/pdfium/) | BSD-3 | CGPDF (Q05) |

| Ticket | What | Needs | State |
|---|---|---|---|
| Q01 | CGContext, paths, images, gradients | N02, E03, I01 | waiting |
| Q02 | Color management | Q01 | opt-in |
| Q03 | CoreText and fonts | Q01, R04, I01 | waiting |
| Q04 | ImageIO codecs | Q01, I01 | waiting |
| Q05 | CGPDF, PDFKit basics | Q01, Q03 | opt-in |
| Q06 | IOSurface | K02, K07 | waiting |
| Q07 | CoreImage subset | Q01, M04 | opt-in |
| G7 | Gate: first pixels | Q01, Q03, Q04, X01, E03, E02 | waiting |

E04 rank: *pending E04*. E01: CoreGraphics 25 apps / 1,293 imports; CoreText 10 / 252; ImageIO 11 / 160; ColorSync 6; CoreImage 3; PDFKit 2. Most CoreText use arrives indirectly through AppKit's text system.

### 3. Core Animation (QuartzCore)

CALayer tree, transactions and implicit animation, rendered by a server in the compositor process; CPU first, Vulkan later.

| Source | Licence | Use |
|---|---|---|
| Original code | Apache-2.0 | M03, M07 (no usable open implementation of Apple's model) |
| GNUstep [quartzcore](https://github.com/gnustep/libs-quartzcore) | LGPL-2.1+ | Reference; incomplete |
| Skia / tiny-skia, pixman | BSD-3, MIT | Layer rasterization and CPU composition |

| Ticket | What | Needs | State |
|---|---|---|---|
| M03 | Layer tree, transactions, animation, CPU render server | Q01, X01, Q06 | waiting |
| M06 | CAMetalLayer and MetalKit | M03, M04 | opt-in |
| M07 | GPU compositing, IOSurface layers, zero-copy scanout | M03, M02 | opt-in |

E04 rank: *pending E04*. E01: QuartzCore 16 apps / 186 imports, plus every layer-backed AppKit view and all SwiftUI rendering.

### 4. AppKit (with Foundation underneath)

Foundation and AppKit come from an imported base rebuilt against Apple's objc4 (R01); GNUstep's own runtime ABI cannot load Apple metadata. N01 picks the base against E04 demand.

| Source | Licence | Use |
|---|---|---|
| [darling-foundation](https://github.com/darlinghq/darling-foundation) | LGPL-2.1 | Foundation candidate (N01) |
| GNUstep [libs-base](https://github.com/gnustep/libs-base), [libs-gui](https://github.com/gnustep/libs-gui) | LGPL-2.0+ | Broadest Foundation/AppKit candidate; GNUstep look must be replaced |
| Cocotron ([darling-cocotron](https://github.com/darlinghq/darling-cocotron)) | MIT | AppKit candidate; dated, no Auto Layout |
| [swift-corelibs-foundation](https://github.com/swiftlang/swift-corelibs-foundation) CF | Apache-2.0 + Swift exception | CoreFoundation (R03) |
| [kiwi](https://github.com/nucleic/kiwi) | BSD-3 | Cassowary solver for Auto Layout (U07) |
| Apportable Foundation | MPL-2.0 / LGPL | Reference |

| Ticket | What | Needs | State |
|---|---|---|---|
| N01 | Choose the Foundation/AppKit base | E04, R01, I04 | waiting |
| N02–N06 | Values and collections, run loops, files/bundles/defaults, archiving (nib base), KVC/KVO | N01 chain | waiting |
| U01 | NSApplication, NSWindow, NSView, events | N01, N03, Q01, X02 | waiting |
| U02 | Nib and storyboard loading | U01, N05 | waiting |
| U03 | Controls and cells | U01 | waiting |
| U04 | Text system | U03, Q03, N06 | waiting |
| U05 | Scroll, table, outline, collection views | U03 | waiting |
| U06 | Menus and the global menu bar | U01, X03 | waiting |
| U07 | Auto Layout, stack views | U01 | waiting |
| U08 | Documents, open/save panels, alerts | U03, N04, K09 | waiting |
| U10, U11 | Appearance and images; accessibility | U03 | waiting |
| U09, U12, U17 | Pasteboard/drag; asset catalogs; printing stubs | | opt-in |
| H04 | v1 "one GUI path" placeholder | G2 | opt-in; superseded by U/X/Q |
| G8 / G9 | Gates: our AppKit app; three third-party apps + holdout | see tasks.json | waiting |

E04 rank: *pending E04*. E01: AppKit 27 apps / 4,951 imports; Foundation 27 / 11,366; CoreFoundation 27 / 4,552; libobjc 27 / 5,047.

### 5. SwiftUI (with Combine)

Binary compatibility with Apple's SwiftUI metadata and mangled symbols, not source compatibility. OpenSwiftUI helps with API shape, not ABI.

| Source | Licence | Use |
|---|---|---|
| [OpenSwiftUI](https://github.com/OpenSwiftUIProject/OpenSwiftUI), [OpenAttributeGraph](https://github.com/OpenSwiftUIProject/OpenAttributeGraph) | MIT | API surface, attribute graph (U14–U16) |
| [OpenCombine](https://github.com/OpenCombine/OpenCombine) (Darling fork is newer) | MIT | Combine with Apple's ABI (U13) |
| [Swift runtime and stdlib](https://github.com/swiftlang/swift) | Apache-2.0 + RLE | L15, L16 underneath |

| Ticket | What | Needs | State |
|---|---|---|---|
| U13 | Combine | L16 | opt-in |
| U14 | SwiftUI ABI spike: symbols, metadata, witness tables the E01 apps bind | L16, E04 | opt-in |
| U15 | SwiftUI core: View, state, graph, layout, hosting in NSWindow | U14, U07, M03, U13 | opt-in |
| U16 | Controls and navigation | U15, U04, U05 | opt-in |

E04 rank: *pending E04*. E01: SwiftUI 18 apps / 8,871 imports (the largest framework import count after Foundation); Combine 13 / 694; Swift runtime 22. **G9 already needs U16, yet U13–U16 are opt-in** (see gaps).

### 6. Metal mapped to Vulkan

Metal implemented on Vulkan; Vulkan reaches the host GPU through virtio-gpu Venus, or runs in software. Shaders arrive as AIR in `.metallib` and are translated to SPIR-V. MoltenVK goes the other way (Vulkan on Metal) and is a reference for the API mapping only.

| Source | Licence | Use |
|---|---|---|
| [Indium + Iridium](https://github.com/darlinghq/indium) | 0BSD | Metal runtime on Vulkan; AIR/metallib to SPIR-V (M04, M05) |
| [darling-metal](https://github.com/darlinghq/darling-metal) | MPL-2.0 | Objective-C Metal API over Indium (M04) |
| Mesa Venus, lavapipe ([mesa](https://gitlab.freedesktop.org/mesa/mesa)) | MIT (audit per file) | Guest Vulkan over virtio-gpu; software Vulkan (M02) |
| [Vulkan-Loader](https://github.com/KhronosGroup/Vulkan-Loader), [SPIRV-Tools](https://github.com/KhronosGroup/SPIRV-Tools), [SPIRV-Cross](https://github.com/KhronosGroup/SPIRV-Cross) | Apache-2.0 | Loader, validation |
| mslc | MIT, early | MSL source to SPIR-V for `newLibraryWithSource` |
| [MoltenVK](https://github.com/KhronosGroup/MoltenVK), ANGLE, DXVK | Apache-2.0, BSD-3, Zlib | Translation-layer patterns; reference |
| metal2vulkan | GPL/LGPL-3 | Excluded in prior-art review |

| Ticket | What | Needs | State |
|---|---|---|---|
| M01 | virtio-gpu driver | F09, K02 | waiting |
| M02 | Vulkan in the guest (Venus, lavapipe) | M01, L08, I01 | opt-in |
| M04 | Metal API on Vulkan | M02, R01, Q06, I01 | opt-in |
| M05 | AIR to SPIR-V | E01, L08, I01 | opt-in |
| M08 | Measure what Metal apps need; decide if G10 joins G12's path | E01, M05 | opt-in |
| G10 | Gate: GPU app | G8, M04–M08 | waiting |

E04 rank: *pending E04*. E01: Metal 5 apps / 17 imports; one ships a metallib (iTerm2); OpenGL 1. Metal stays off the G8/G9 path.

## Gaps

Frameworks E01 shows in heavy use with no ticket, plus mismatches between demand and ticket track:

| Gap | E01 signal | Proposal |
|---|---|---|
| SwiftUI and Combine are opt-in though G9 needs U16 | 18 apps import SwiftUI | `dispatch.py enable U16` (pulls U13–U15); start U14 as soon as L16 and E04 land |
| Carbon / HIToolbox (global hotkeys, input sources, TIS) | 19 apps | New ticket, original code, scoped to E04-ranked symbols |
| ApplicationServices: AXUIElement client across processes, CGEvent taps and posting | 22 apps | U11 covers the AX server; add a child for cross-process client and CGEvent, tied to X02 window ids |
| ServiceManagement (login items, `SMAppService`) | 21 apps | New ticket under Y (launchd services) |
| UserNotifications | 14 apps | New ticket; X03 shell shows them |
| `NSStatusItem` menu-bar extras | 14 agent apps | Make it explicit in X03 and U06 acceptance |
| `CGWindowList` and display APIs (X06) opt-in | window managers in corpus | Enable X06 if E04 ranks it for G9 picks |
| WKWebView outside Sparkle | 13 apps | W01–W03 exist (G11); Sparkle's update UI can be a stub that refuses |
| IOKit user clients beyond K07 | 22 apps | Wait for E04 per-symbol list |
| Project-owned Xcode builds for G7/G8 | need a Mac | Blocked on reference Mac access, as C01 |
| E02/E03 reference capture and comparator | every GUI gate | Critical path for grading, not for building |

## Proposed order

Until E04 lands this uses E01 framework counts; reorder within a step once E04's symbol ranks are on `main`. Each step names the demo it buys ([milestone ladder](../plan/v2/PLAN.md#0-milestone-ladder)).

| # | Work | Why here | Demo / gate | E04 rank |
|---|---|---|---|---|
| 1 | Land X01 (#68); then M01 and X04 | Independent of the runtime stack; unblocks every pixel | Rung 10: a window on screen | pending E04 |
| 2 | E04, then N01 base choice; N02, N03, N05 | 27/27 apps; N01 is blocked only on E04, R01, I04 | Rung 7 (with R01, R03) | pending E04 |
| 3 | Q01 → Q03 → Q04, with E03 | 25 apps link CG; G7 needs all three | Rung 11 / G7 | pending E04 |
| 4 | X02, U01, U03, U02, U06, U08, U10, U11 | The G8 set | Rungs 12–13 / G8 | pending E04 |
| 5 | M03 (CPU) and U07 | 16 apps link QuartzCore; U15 needs both | prerequisite for SwiftUI | pending E04 |
| 6 | Enable and run U13 → U14 → U15 → U16 | 18 apps import SwiftUI; required by G9 | Rung 14 | pending E04 |
| 7 | U04, U05, N06; gap tickets (Carbon, AX client/CGEvent, ServiceManagement, UserNotifications, status items) | Long tail the G9 picks will hit first | Rung 15 / G9 | pending E04 |
| 8 | M08 first, then M02, M04, M05, M06, M07 | 5 apps link Metal, 1 ships a metallib; M08 decides G10's place | Rung 16 / G10 | pending E04 |

Critical path to G8: E04 → N01 → N02/N03 → U01 → U02/U03 → G8, with Q01 and X02 joining at U01. E04 is the first item on it that is not yet started.

## Not in scope here

WebKit (W tickets, G11), launchd and system services (Y), packaging and `.dmg` install (Z), physical hardware (H01–H03, G5). See [plan/v2/PLAN.md](../plan/v2/PLAN.md) §2.
