# Tirol v2: prior art

Open-source work we could build on, layer by layer. Every license below was read at source (the repository's LICENSE/COPYING file or file headers, through `gh api` or the project's own git host) on 2027-01-01, not taken from GitHub's detected SPDX, which is wrong for several of these (GNUstep, Mesa's mirror, libclosure). Where we could not verify, the row says so.

Column meanings:

- **Allowlist** records where each license stood against the v1 allowlist in `docs/decisions.md`. Since Mohamed's 2027-01-01 01:41 decision, any open-source license may enter, so this column now only shows which obligations come with the code (see `licensing-options.md`). Letters name the earlier options: **e** wider permissive set, **f** MPL-2.0, **b** LGPL, **c** APSL-2.0, **d** GPL. "Never" still means never: proprietary or restricted.
- **Saved** is an estimate in person-weeks (pw) of implementation avoided if the source were usable, assuming Tirol still owns integration and ABI. These are judgment figures, not measurements; use them to rank, not to schedule.
- **Risk** is integration risk: how likely the code fights our ABI, build or architecture.

Claims in projects' READMEs ("runs Firefox", "runs Hex Fiend") are quoted as claims; none was reproduced.

## 1. Whole-system comparators

These projects attempt what Tirol attempts. With any open-source license allowed, Darling's and PureDarwin's open code is now a direct source (I02, I03); their Linux- or XNU-specific parts are not needed on Tirol's kernel.

| Project | License (verified) | What it is | Maturity | Use for Tirol |
|---|---|---|---|---|
| Darling (darlinghq/darling) | GPL-3.0 top level; submodules vary (below) | Darwin userland on Linux via a server process and Linux syscalls | Active, nightly builds 2026-12-30. CLI apps work; GUI "in development" | Comparator and bug reference. Several submodules are permissive and reusable (Indium, Cocotron fork, OpenSwiftUI family, libdispatch) |
| PureDarwin | New code MPL-2.0 OR BSD-2; Apple parts APSL-2.0; AppKit from Cocotron (MIT); also ships Apple's proprietary `APPLE_DRIVER_LICENSE.txt` | Bootable Darwin distribution | Active; README claims stock Firefox runs unmodified since Oct 2026 | Comparator only (decision 5). Its BSD-2-electable code would be reusable if that decision changes |
| ravynOS | No root license; Cocotron-lineage frameworks MIT; kernel from XNU (APSL) | FreeBSD-based OS with Mac-like frameworks | Slow | Reference for Cocotron-lineage AppKit |
| Scion | MIT for own code, but `sdk/darwin` contains APSL Apple headers and `sdk/include/Metal` is MPL | Mac app runner | v0.6.3 (2026-12-24), one author. README claims Hex Fiend, Maccy, Itsycal run | Comparator; do not vendor the SDK directories |
| maloader | Contradictory license statements | Mach-O loader on Linux | Dead | None |
| touchHLE | MPL-2.0 | iPhone OS 2 emulator | Active | Idea reference only (f) |

Darling submodules (each verified separately):

| Submodule | License | Notes |
|---|---|---|
| darlingserver, libxpc | GPL-3.0-or-later | d only |
| darling-foundation | LGPL-2.1 | Derived from Apportable/GNUstep lineage; b |
| darling-corefoundation | APSL-2.0 + MPL-2.0 + Apache-2.0 w/ RLE files | Mixed; c and f |
| darling-cocotron | MIT | Allowlisted |
| darling-metal | MPL-2.0 | ObjC Metal API over Indium; f |
| indium (Indium + Iridium) | 0BSD | Metal runtime on Vulkan plus AIR/metallib to SPIR-V. Allowlisted. The biggest single find |
| corecrypto rewrite | GPL-3 | d only |
| objc4, dyld, Libc forks | APSL-2.0 | c |
| libdispatch fork | Apache-2.0 | Allowlisted |
| OpenSwiftUI, OpenAttributeGraph, OpenCombine (upstream repos) | MIT | Allowlisted; see layer 7 |

## 2. Layer by layer

### Layer 0–1: kernel, dyld, libSystem

| Source | License (verified) | Allowlist | Coverage | Maturity | Saved | Risk | Tickets |
|---|---|---|---|---|---|---|---|
| Apple xnu | APSL-2.0 plus `APPLE_OSREFERENCE_LICENSE_HEADER` field-of-use clause ("may not be used to create … unlicensed copies of an Apple operating system") | Never, even under c | Full kernel | Current | n/a | Legal | Read for facts only (A11 decision 2) |
| Apple dyld | APSL-2.0 | c | Loader, closures | Current | 15–30 | Medium: assumes shared cache | L01, L03 |
| Apple Libc | APSL-2.0, mixed with BSD-4 files | c, and BSD-4 needs review | Darwin libc variants | Current | 10–20 | Medium | L05 |
| Apple libpthread | APSL-2.0 | c | Full | Current | 4–8 | Low | L06 |
| Apple libmalloc | APSL-2.0 | c | Full | Current | 4–8 | Low | L07 |
| Apple libplatform | Apache-2.0 | Yes | os_unfair_lock, atomics, string primitives | Current | 2–4 | Low | L06 |
| Apple Libsystem | APSL-2.0 | c | Umbrella init | Current | 1–2 | Low | L04 |
| Apple Libinfo | APSL-1.1 | Not covered by any option as written | getpwnam family | Old | 2–3 | Low | L11 (original) |
| Apple libclosure | No license terms (unexpanded placeholder in files) | No | Blocks runtime | Current | 1 | Legal | Not a source; use compiler-rt |
| LLVM compiler-rt BlocksRuntime | MIT header in runtime.c | Yes | Blocks runtime core | Stable | 1–2 | Low | L09 |
| LLVM libc++, libc++abi, libunwind, compiler-rt | Apache-2.0 WITH LLVM-exception | Yes | C++ runtime | Stable | 8–15 | Low | L08 |
| mimalloc | MIT | Yes | Allocator core | Stable | 2–4 | Low | L07 |
| FreeBSD libc | BSD-2/3 (per-file) | Yes | Most of libc | Stable | 8–15 | Medium: layout differences | L05 |
| musl | MIT | Yes | libc routines | Stable | 3–6 | Medium | L05 |
| Apple Libm | Could not verify | Unknown | | | | | L05 uses FreeBSD msun |

### Layer 2: libdispatch, libobjc, CF, Swift runtime

| Source | License (verified) | Allowlist | Coverage | Maturity | Saved | Risk | Tickets |
|---|---|---|---|---|---|---|---|
| Apple libdispatch | Apache-2.0 | Yes | Full, Darwin paths included | Current | 8–12 | Medium: needs workq/kevent_qos (K01, K04) | R02 |
| swift-corelibs-libdispatch | Apache-2.0 WITH Runtime Library Exception | e | Portable | Current | 8–12 | Medium | R02 |
| Apple objc4 | APSL-2.0 | c | The Apple ABI runtime | Current | 15–25 | Low under c; the fidelity bottleneck under a | R01 |
| GNUstep libobjc2 | MIT | Yes | ObjC runtime | Active | 0 for ABI | High: GNUstep ABI, cannot read Apple metadata | Reference only |
| swift-corelibs-foundation `Sources/CoreFoundation` | Apache-2.0 WITH Swift-exception (Apple CF relicensed) | e | CF core | Current | 15–30 | Medium: built for non-Darwin; toll-free bridge to add | R03 |
| Apple CF-1153 etc. | APSL-2.0 | c | CF | Stale since 2021 | 15–30 | Medium | R03 |
| opencflite | APSL-2.0 | c | CF | Dead | — | — | None |
| Swift runtime and stdlib | Apache-2.0 WITH Runtime Library Exception | e | Swift runtime | Current | 20–40 | Medium: must match Apple's shipped ABI version | L16 |
| ICU (Apple's and upstream) | Unicode-3.0 plus legacy ICU and ipadic terms in the same file | Yes for Unicode-3.0; ipadic data needs review | Full | Current | 10–20 | Low | R04 |

### Layer 3: Foundation and Core Data

| Source | License (verified) | Allowlist | Coverage | Maturity | Saved | Risk | Tickets |
|---|---|---|---|---|---|---|---|
| swift-corelibs-foundation (Swift Foundation) | Apache-2.0 WITH Swift-exception | e | Swift API, not the ObjC classes | Current | 10–20 | High: Swift-first, not ObjC ABI | N02–N06 reference |
| swift-foundation | Apache-2.0 WITH RLE | e | Swift value types | Current | 5–10 | Medium | N03, N06 |
| GNUstep libs-base | LGPL-2.0-or-later (library code; GitHub mis-detects GPL) | b | Broad NS classes | Active (0.33, 2026-11-29) | 40–80 | High: GNUstep ABI, needs recompiling against R01 | N01, N02–N06 under b |
| Cocotron Foundation (darling-cocotron) | MIT | Yes | Medium NS coverage | Dead upstream, alive in forks | 20–40 | Medium: old, needs modern API | N01, N02–N06 under a |
| Apportable Foundation | MPL-2.0, some LGPL-2.1 and CF-Lite APSL files | f / b / c per file | NS classes | Dead | 10–20 | High | Reference |
| darling-foundation | LGPL-2.1 | b | Broad | Active | 30–60 | High | Reference |
| SQLite | Public domain (blessing) | e | Full | Stable | 20+ | Low | N09 |
| libxml2, expat | MIT | Yes | XML | Stable | 3–6 | Low | N05 |
| nghttp2, c-ares | MIT | Yes | HTTP/2, DNS | Stable | 4–8 | Low | N07 |
| curl | curl (MIT-like) | e | HTTP client | Stable | 5–10 | Low | N07 optional |

### Layer 4: Security and networking

| Source | License (verified) | Allowlist | Coverage | Maturity | Saved | Risk | Tickets |
|---|---|---|---|---|---|---|---|
| BoringSSL | Apache-2.0 (current tree) | Yes | TLS, crypto | Current | 20–40 | Low | S01 |
| OpenSSL 3 | Apache-2.0 | Yes | TLS, crypto | Current | 20–40 | Low | S01 |
| rustls + ring | Apache/ISC/MIT; ring Apache AND ISC | Yes | TLS 1.2/1.3 | Current | 15–30 | Low | S01 |
| LibreSSL | OpenSSL + ISC | e (OpenSSL legacy) | TLS | Current | — | Low | Not needed |
| aws-lc | Mixed | Check per file | | | | | Not needed |
| Apple Security | APSL-2.0 | c | Trust, keychain | Current | 10–20 | Medium | S02, S04 |
| Apple corecrypto | Proprietary (internal use only) | Never | | | | | None |
| Apple CommonCrypto | APSL-2.0 | c | API surface | Current | 2–4 | Low | S01 |
| Mozilla certdata.txt | MPL-2.0 (header checked in the Firefox tree) | f | Root CA list | Current | 1 | Low | S02 |
| Apple mDNSResponder | Apache-2.0 (core), BSD-3 client | Yes | mDNS/DNS-SD | Current | 4–8 | Low | S03 |
| Apple configd | APSL-2.0 | c | SystemConfiguration | Current | 4–8 | Low | S03 |

### Layer 5: CoreGraphics, CoreText, ImageIO

| Source | License (verified) | Allowlist | Coverage | Maturity | Saved | Risk | Tickets |
|---|---|---|---|---|---|---|---|
| tiny-skia | BSD-3 | Yes | 2D raster, paths, gradients | Stable | 15–25 | Low | Q01 |
| Skia | BSD-3 | Yes | Full 2D, GPU | Current | 30–50 | Medium: size, build | Q01 later |
| vello | Apache/MIT | Yes | GPU 2D | Pre-1.0 | 10–20 | Medium | Q01 later |
| Cairo | LGPL-2.1 OR MPL-1.1 | b | 2D | Stable | — | — | Not needed |
| pixman | MIT | Yes | Compositing primitives | Stable | 2–4 | Low | X01 |
| Little-CMS (lcms2) | MIT | Yes | ICC CMS | Stable | 4–8 | Low | Q02 |
| HarfBuzz | MIT-Modern-Variant | e | Shaping | Current | 20–40 | Low | Q03 |
| HarfRust | MIT (rustybuzz archived) | Yes | Shaping | Active | 15–30 | Low | Q03 |
| Fontations (skrifa, read-fonts) | MIT/Apache | Yes | Outlines, hinting | Active | 8–15 | Low | Q03 |
| FreeType | FTL OR GPL-2 | e (FTL) | Outlines, hinting | Stable | 10–20 | Low | Q03 |
| swash, cosmic-text | MIT/Apache | Yes | Shaping/layout | Active | reference | Low | Q03 |
| fontconfig | HPND-style | e | Font matching | Stable | 3–5 | Low | Q03 |
| Noto, Inter, Liberation fonts | OFL-1.1 | e (as data) | Fonts | Current | n/a | Low | Q03 |
| image-rs | MIT/Apache | Yes | PNG, JPEG, GIF, BMP, ICO, TIFF, WebP | Active | 6–10 | Low | Q04 |
| Wuffs | MIT and Apache | Yes | Safe PNG/JPEG/GIF | Active | 3–6 | Low | Q04 |
| libpng | libpng-2.0 | e | PNG | Stable | 2 | Low | Q04 |
| libjpeg-turbo | IJG AND BSD-3 AND Zlib | e | JPEG | Stable | 3 | Low | Q04 |
| libtiff | libtiff | e | TIFF | Stable | 3 | Low | Q04 |
| giflib | MIT | Yes | GIF | Stable | 1 | Low | Q04 |
| libwebp | BSD-3 | Yes | WebP | Stable | 2 | Low | Q04 |
| lzfse | BSD-3 | Yes | LZFSE | Stable | 1 | Low | Q04, Z01 |
| zlib / zstd | Zlib / BSD-3 OR GPL-2 | Yes | Compression | Stable | 2 | Low | L05 |
| pdfium | BSD-3 style (Google header) | Yes | PDF render | Current | 30–50 | Medium: size | Q05 |
| GNUstep opal, libs-corebase | LGPL-2.1+ | b | CG and CF | Incomplete | 5–10 | High | Reference |

### Layer 6: QuartzCore and Metal

| Source | License (verified) | Allowlist | Coverage | Maturity | Saved | Risk | Tickets |
|---|---|---|---|---|---|---|---|
| Mesa: lavapipe, Venus, virgl, Honeykrisp, KosmicKrisp | MIT for these drivers (Mesa as a whole has mixed files; audit per file). Real repo is gitlab.freedesktop.org/mesa/mesa; github.com/mesa/mesa is an unrelated project | Yes | Vulkan on CPU and over virtio-gpu | Current | 100+ | Medium: porting to Tirol's kernel and IOKit shape | M01, M02 |
| virglrenderer | MIT | Yes (host side) | Host Venus/virgl | Current | 20+ | Low | M01 |
| Vulkan-Loader | Apache-2.0 | Yes | Loader | Current | 2–4 | Low | M02 |
| Indium + Iridium (darlinghq/indium) | 0BSD | Yes | Metal runtime on Vulkan; AIR/metallib to SPIR-V | Active | 150–300 | Medium: Darling-shaped, needs our ObjC layer | M04, M05 |
| mslc | MIT | Yes | MSL source to SPIR-V | Early | 10–30 | High | M05 |
| darling-metal | MPL-2.0 | f | ObjC Metal API | Active | 10–20 | Medium | M04 under f |
| metal2vulkan | GPL/LGPL-3 | No | | | | | Excluded |
| SPIRV-Tools, SPIRV-Cross | Apache-2.0 | Yes | Validation, cross-compile | Current | 5–10 | Low | M05 |
| wgpu, naga | MIT/Apache | Yes | No MSL front end | Current | reference | High | None |
| MoltenVK | Apache-2.0 | Yes | Vulkan on Metal (wrong direction) | Current | reference | n/a | Reference for API mapping |
| ANGLE, DXVK | BSD-3, Zlib | Yes | Translation layer patterns | Current | reference | n/a | Reference |
| GNUstep quartzcore | LGPL-2.1+ | b | CALayer | Incomplete | 3–5 | High | Reference |

### Layer 7: AppKit, SwiftUI, Combine

| Source | License (verified) | Allowlist | Coverage | Maturity | Saved | Risk | Tickets |
|---|---|---|---|---|---|---|---|
| Cocotron AppKit (darling-cocotron, ravynOS) | MIT | Yes | Core AppKit, dated | Forks alive | 40–80 | Medium-high: old API level, no Auto Layout | U01–U11 under a |
| GNUstep libs-gui, libs-back | LGPL-2.0-or-later | b | Broad AppKit | Active | 60–120 | High: GNUstep ABI and look; must rebuild on R01 | U01–U11 under b |
| kiwi | BSD-3 | Yes | Cassowary solver | Stable | 2–4 | Low | U07 |
| OpenSwiftUI | MIT | Yes | SwiftUI API surface | Active | 40–80 | High: source compatibility, not Apple's binary ABI | U14, U15, U16 |
| OpenAttributeGraph | MIT | Yes | AttributeGraph | Active | 10–20 | High | U15 |
| OpenCombine | MIT | Yes | Combine | Last push 2024-01; Darling fork | 6–10 | Medium | U13 |
| iced, egui | MIT | Yes | Rust UI | Active | none for ABI | n/a | None |
| Qt, GTK | Copyleft | b | | | | | None |
| Slint | GPL or proprietary | No | | | | | None |

### Layer 8: WebKit

| Source | License (verified) | Allowlist | Coverage | Maturity | Saved | Risk | Tickets |
|---|---|---|---|---|---|---|---|
| WebKit (WebCore, JavaScriptCore, WTF) | BSD-2 plus LGPL-2 files in each of the three; no useful permissive subset | b | The engine Mac apps link | Current | 2000+ | Medium under b: platform layer (~5% of tree) to reimplement on our CG/CT | W01–W03 |
| Ladybird | BSD-2-Clause | Yes | Engine, LibJS | Very active, alpha | 500+ | High: not WebKit API, WPT lower | W01–W03 under a |
| Servo | MPL-2.0 | f | Engine | Active | 500+ | High | W01 under f |
| Chromium / CEF | BSD-3 with LGPL in Blink (not re-verified) | b | Engine | Current | 2000+ | High: not WebKit API | Not planned |

### Layer 9: window server and compositor

| Source | License (verified) | Allowlist | Coverage | Maturity | Saved | Risk | Tickets |
|---|---|---|---|---|---|---|---|
| libwayland, wayland-protocols | MIT | Yes | Protocol | Stable | 4–8 | Low | X01, X02 |
| Smithay | MIT | Yes | Compositor toolkit (Rust) | Pre-1.0, active | 15–30 | Medium | X01 |
| wlroots, Weston, cage | MIT | Yes | Compositor (C) | Stable | 15–30 | Medium: Linux assumptions (DRM, udev) | X01 |
| libinput | MIT | Yes | Input | Stable | 3–5 | Medium: evdev | X04 |
| libxkbcommon | MIT plus HPND/X11 variants | e for some files | Keymaps | Stable | 3–5 | Low | X04 |
| niri, mutter, KWin | GPL | d | | | | | None |
| PipeWire | MIT core; ALSA plugin LGPL; JACK GPL-2 | Yes (core only) | Audio graph | Current | 5–10 | Medium | X07 |
| alsa-lib | LGPL-2.1 | b | | | | | None |

### Layer 10: launchd and services

| Source | License (verified) | Allowlist | Coverage | Maturity | Saved | Risk | Tickets |
|---|---|---|---|---|---|---|---|
| Apple launchd-842 (about OS X 10.10) | Apache-2.0 | Yes | launchd, launchctl, liblaunch | Frozen, predates modern XPC | 8–15 | Medium: old behavior | Y01 |
| Apple libxpc | Not published | n/a | | | | | L14 original |
| darling libxpc | GPL-3.0-or-later | d | | | | | Reference |
| Apple mDNSResponder | Apache-2.0 / BSD-3 | Yes | Bonjour | Current | 4–8 | Low | S03 |

### Layer 11: installer, packaging, hardware

| Source | License (verified) | Allowlist | Coverage | Maturity | Saved | Risk | Tickets |
|---|---|---|---|---|---|---|---|
| Apple ld64, cctools | APSL-2.0 | c | codesign format, linker | Current | 5–10 | Low | S04 reference |
| libarchive | BSD-2, some files mixed | Yes (check files) | xar, pkg, zip | Stable | 4–8 | Low | Z01, Z02 |
| zlib, lzfse | Zlib, BSD-3 | Yes | DMG/pkg compression | Stable | 1–2 | Low | Z01 |

## 3. What changed the plan

- **Darling already builds a Darwin userland as Mach-O dylibs**, on Apple's objc4, dyld and Libc forks. Tirol's shortest path is to run that userland on Tirol's own `libsystem_kernel`, in place of Darling's Linux-facing bottom (I02). Apple's own releases, built the way PureDarwin builds them, are the comparison (I03), and I04 picks per library. This turns L05–L07, R01 and R03 from write-from-scratch into import-and-fit. Darling's arm64 status is unverified and is the first thing I02 measures.
- **Indium (0BSD) covers most of the Metal runtime and the AIR translator**, and darling-metal (MPL-2.0) supplies the Objective-C layer. G10 moves from research to integration.
- **WebKit is usable**, since LGPL is allowed, so WKWebView fidelity no longer depends on a Ladybird shim. The remaining work is WebKit's platform layer on our CG, CoreText and QuartzCore, plus JIT on Tirol.
- **Foundation and AppKit come from darling-foundation, GNUstep or Cocotron**, chosen in N01 against measured demand. All of them must be rebuilt against Apple's objc4; GNUstep's own runtime ABI does not load Apple metadata.
- **launchd-842 (Apache-2.0) and Darling's libxpc (GPL-3)** give Y01 and L14 working code to start from.
- **Still excluded:** xnu code (OSREFERENCE clause), corecrypto (proprietary), libclosure (no license terms), PureDarwin's `APPLE_DRIVER_LICENSE` files, and every Apple binary, font and artwork file.

## 4. Could not verify

- Apple Libm's license terms.
- The runtime claims in Darling, PureDarwin and Scion READMEs.
- Chromium's full license set (not re-checked; not planned).
- Per-file licensing inside Mesa beyond the named drivers; M01/M02 must run an SPDX audit of the files they vendor.
