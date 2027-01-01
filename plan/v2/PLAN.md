# Tirol v2 | From the kernel to a macOS-compatible desktop

**Goal.** Run real, unmodified macOS arm64 command-line and GUI applications on Linux hosts, inside a Tirol guest. The guest is the original Rust kernel from v1 with a Darwin userland built from the best open-source prior art: Darling, Apple's open-source releases, GNUstep, WebKit, Mesa and Indium. Tirol is compatible with macOS; it is not macOS. No Apple proprietary code, frameworks, binaries, apps, artwork, fonts or Tahoe look enter Tirol.

**License basis.** Mohamed decided on 2027-01-01 at 01:41 that any open-source license may be used, and that Tirol may be relicensed. The plan builds on prior art directly. `licensing-options.md` recommends keeping Tirol's own code Apache-2.0 with per-component licenses, and explains why.

This plan extends v1 (root `PLAN.md`, gates G1–G5). It does not change v1 tickets, the running swarm or `planning/tasks.json`. The coordinator merges `plan/v2/tasks.json` into the live queue.

## 0. Milestone ladder

A demoable win every few hours at first, then every few days. Each rung has a visible artifact, a terminal recording or a screenshot captured by E07 and bound to a fresh A08 challenge. An evaluator thread grades each rung; the implementer never does. Rungs that coincide with a gate (G1–G3 from v1, G6–G12 below) are graded as that gate. "Earliest" counts from the approval of v2, at the swarm's v1 pace, and assumes the open v1 PRs land. It is an estimate.

| Rung | Demo | Artifact | Tickets | Earliest |
|---|---|---|---|---|
| 1 | **Tirol boots with a logo.** Original Tirol logo, then the boot log on the QEMU display | Screenshot | X09, E07 | Hours |
| 2 | **G1: synthetic Mach-O** at EL0, exit 37, a fault, a fresh process (v1) | Recording | v1 B01, B05, C06 | Day 1–2 |
| 3 | **G2: a Mac-built C program** matches the Mac (v1) | Recording | v1 C05, D04 | Day 1–3 |
| 4 | **G3: jq on Tirol** (v1), after the TLS divergence C02 found | Recording | L01, v1 | Day 2–4 |
| 5 | **Darling's libSystem on Tirol.** Darling-built `echo`, `ls`, `cat` run on Tirol's kernel | Recording | L04, I01, I02 | Day 2–5 |
| 6 | **An interactive shell.** zsh with pipes, job control and `$?` | Recording | K14, K03, K11, I05 | Day 3–7 |
| 7 | **Objective-C hello.** A Mac-built ObjC tool prints through NSLog with objc4, CF and Foundation | Recording | I04, R01, R03, N02 | Week 1–2 |
| 8 | **Swift hello** with `async`/`await` | Recording | L15, L16, R02, K01, K04 | Week 1–2 |
| 9 | **G6: Foundation CLI** | Recording | see §3 | Week 2–3 |
| 10 | **A window on screen.** A guest Wayland client's window composited onto the framebuffer | Screenshot | X01, X09 | Week 1–2 |
| 11 | **Drawn by CoreGraphics.** "Hello, Tirol" in an open font, drawn by CG and CoreText in the guest and shown in that window; this is G7 | Screenshot | Q01, Q03, Q04 | Week 2–3 |
| 12 | **AppKit hello world.** A window with a label and a button that reacts to a replayed click, on the N01 base (GNUstep or Cocotron) | Screenshot and recording | N01, U01, U03, X02, X04 | Week 2–4 |
| 13 | **G8: our Xcode-built app** with a nib, menu, typing, open and save | Recording | see §3 | Week 3–6 |
| 14 | **A real third-party Mac app shows its window.** First app from the E01 corpus launches and draws | Screenshot | E01, E04, U02–U10 | Week 4–8 |
| 15 | **G9: three third-party apps** complete workflows, plus a holdout | Recording | see §3 | Month 2–3 |
| 16 | **A Metal triangle**, then G10 | Screenshot | M01–M06, then G10 | Month 1–3 |
| 17 | **A web page in WKWebView**, then G11 | Screenshot | W01–W03, then G11 | Month 2–4 |
| 18 | **G12: a desktop session** with five apps, copy and paste, a `.dmg` install | Recording | see §3 | Month 3–6 |
| — | G5 (v1): physical hardware | as v1 | v1 H tickets, Z05 | After G12 |

Rungs 1–6 need no GUI stack and mostly reuse code, so the first week has a win every few hours to a day. After rung 14, long stretches between rungs get interim artifacts from E06: the per-app compatibility report regenerates on every merge and shows the count of apps and workflows moving.

| File | What it holds |
|---|---|
| `plan/v2/PLAN.md` | This file: architecture, layer map, gates, scale and risk, first tickets |
| `plan/v2/prior-art.md` | Open-source projects per layer, licenses verified at source, savings, risk |
| `plan/v2/licensing-options.md` | The license decision, the recommended license for Tirol, per-component obligations, and the earlier options in brief |
| `plan/v2/tasks.json` | 128 swarm-sized tickets in the v1 schema plus `positive`, `negative`, `base`, `layer` |

## 1. Shape of the system

```
 Linux host (arm64 with KVM for native speed; x86_64 via TCG for tests only)
 └─ QEMU/KVM or crosvm: virtio-gpu (Venus/Vulkan), virtio-input, virtio-fs, virtio-net, virtio-snd
    └─ Tirol guest
       ├─ kernel (Rust): XNU BSD + Mach traps, VM, threads, kqueue/workq, VFS, sockets, IOKit-lite, codesign/sandbox policy
       ├─ /usr/lib: dyld, libSystem (libc, pthread, malloc, dispatch, blocks, xpc, os_log), libobjc, libc++, libicucore, swift runtime
       ├─ /System/Library/Frameworks: CoreFoundation, Foundation, Security, CFNetwork, Network, CoreGraphics, CoreText,
       │   ImageIO, IOSurface, QuartzCore, Metal, MetalKit, AppKit, Combine, SwiftUI, JavaScriptCore, WebKit, CoreAudio …
       ├─ system services: launchd-compatible init, cfprefsd, notifyd, pboard, LaunchServices, logd, fseventsd
       └─ desktop: compositor (Wayland inside the guest) + Tirol shell (original menu bar, dock, launcher, file browser)
```

Design choices that shape every ticket:

1. **Full guest, with a reused userland.** v1 committed to an original kernel, and v2 keeps it. Tirol presents the XNU trap ABI. Above it, v2 takes the userland that Darling already builds as Mach-O dylibs (Apple's objc4, dyld, Libc forks; CF; Foundation; Cocotron AppKit; libxpc). Tirol's own `libsystem_kernel` (L04) replaces Darling's Linux-facing bottom (mldr, darlingserver). Apple's own releases are the comparison, and I04 picks per library. Darling's Linux-process design is not needed on Tirol's kernel.
2. **Our frameworks sit at Apple's install names and export Apple's ABI.** An unmodified app binds `_OBJC_CLASS_$_NSWindow` from `/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit`. The binding, the Objective-C metadata layout, the Swift type metadata and the C struct layouts must match. Where behavior is not in an imported base, we implement it from public facts and reference captures. No shared cache: flat dylibs at the install paths (v1 C02 finding), with re-exports once dyld supports them (L03).
3. **Measure demand before building breadth.** E01/E04 freeze a target app corpus and rank every imported class, selector and symbol by how many target apps need it. Layer tickets implement in that order and every unimplemented entry point traps as `T0 UNSUPPORTED` (v1 `imports.stubs` rule), never a silent success.
4. **Pixels go through our compositor.** AppKit talks Wayland (plus a small Tirol protocol for macOS window semantics) to a compositor inside the guest, which scans out through virtio-gpu. A seamless mode later forwards each window to the host's Wayland session (X05).
5. **GPU through Vulkan.** Metal is implemented on Vulkan; inside the guest Vulkan reaches the host GPU through virtio-gpu Venus (Mesa) or falls back to a software Vulkan. QuartzCore composites on the same path, with a CPU fallback so GUI work never waits on the GPU.
6. **Every gate is graded by an independent evaluator against a reference Mac capture** (v1 rule). GUI evidence is screenshots with a tolerance comparator, an accessibility tree and replayed input, captured on an authorized reference Mac (Limrun macOS VM as in C01).

## 2. Layer map

"Today" is `main` at a397be9 plus open v1 PRs (1 Jan 2027). Gate IDs continue v1: G6–G12 are new.

| # | Layer | What unmodified apps need | Tirol today | v2 tickets | Gates |
|---|---|---|---|---|---|
| 0 | Kernel: XNU syscalls and Mach | ~500 BSD calls, ~60 Mach traps, MIG subsystems (task, thread, vm, host), ports and rights, pthread kernel (`bsdthread_*`, workq, ulock), kqueue with `EVFILT_MACHPORT` and workloops, signals and Mach exceptions, commpage, VFS with Darwin metadata, sockets, IOKit user clients, code-signing state | Boot (A01), traps (A07), MMU (B01, open), 3 BSD calls (B02), task launcher (B05, open); F01 VFS, F02 VM info, F03 threads, F04 Mach IPC in flight | K01–K14 | G6 (CLI), G8 |
| 1 | dyld and libSystem | Chained fixups, TLV, re-exports, `@rpath`, `dlopen`, image notifiers for objc; libSystem umbrella: libc with `$UNIX2003`/`$INODE64` variants and Darwin struct layouts, pthread ABI (static initializers), malloc zones, libm, os_log, notify, libinfo, xpc, copyfile | A12 link plan, C03 host loader, C05 startup (open); C04 flat libSystem with 4 exports; first jq divergence is TLS (C02) | L01–L16, I01–I05 (import Darling or Apple userland) | G3 (v1), G6 |
| 2 | libdispatch and libobjc | Apple-ABI Objective-C runtime (class_ro_t, relative method lists, tagged pointers, non-pointer isa, ARC entry points, `objc_msgSend`), blocks runtime, libdispatch on workq/kevent, Swift runtime and OS overlays | Nothing | R01–R05, L15–L16 | G6 |
| 3 | CoreFoundation and Foundation | CF with toll-free bridging, ICU as `libicucore`, Foundation classes, run loops, bundles, defaults, keyed archives (nib format), plist, URL loading | Nothing | N01–N09 | G6 |
| 4 | Security and networking | CommonCrypto, Security (SecItem keychain, SecTrust, SecCode), TLS, CFNetwork/URLSession, Network.framework, SystemConfiguration, dns_sd | Nothing (F10 networking driver is optional in v1) | S01–S05, K06 | G6, G11 |
| 5 | CoreGraphics, CoreText, ImageIO | CGContext/CGPath/CGImage/CGColorSpace, color management, CoreText layout and font fallback, ImageIO codecs, IOSurface, CGPDF | Nothing | Q01–Q07 | G7 |
| 6 | QuartzCore and Metal | CALayer tree, transactions, implicit animation, CAMetalLayer; Metal API on Vulkan; AIR (metallib) to SPIR-V; MetalKit; virtio-gpu Venus and software Vulkan | Nothing | M01–M08 | G7, G10 |
| 7 | AppKit, then SwiftUI | NSApplication/NSWindow/NSView, nib loading, controls, text system, tables, menus, Auto Layout, documents and panels, pasteboard, appearance, accessibility; Combine; SwiftUI ABI, view graph, controls | H04 in v1 ("one GUI path") is a placeholder; nothing built | U01–U17 | G8, G9 |
| 8 | WebKit | JavaScriptCore framework API, WKWebView with its process model, networking and storage | Nothing | W01–W05 | G11 |
| 9 | Window server and compositor | Compositor in the guest, Wayland client for AppKit with window levels, menu bar, sheets; input, keyboard layouts, IME; HiDPI and `CGDisplay`/`NSScreen`; audio | Nothing | X01–X09 | G7, G8, G12 |
| 10 | launchd and system services | Bootstrap server, launchd plists, XPC service launch, cfprefsd, notifyd, distnoted, pboard, LaunchServices and UTIs, logd, fseventsd, login session | F05 Mach RPC (feature, not started) | Y01–Y08 | G8, G12 |
| 11 | Installer, packaging and hardware | Reproducible system image, `tirol run App.app` on a Linux host, `.zip`/`.dmg`/`.pkg` install, shared folders, clipboard, updates with rollback; later physical hardware (v1 H01–H04) | H01 boot-path design (open); H03 bundles (not started) | Z01–Z06 | G12, G5 (v1) |
| — | Evaluation | App corpus, demand ranking, GUI reference capture, visual comparator, upstream test suites as guest workloads | A08 runner, A09 reference harness, C01/D01 captures | E01–E07 | all |

## 3. Gates after G3

Each gate includes every earlier relevant test. A separate evaluator thread grades it; the implementer never does. Each gate has a frozen holdout that implementers never see (v1 G2/G3 rule).

| Gate | Required demonstration | Negative control | What it buys |
|---|---|---|---|
| **G6 Foundation CLI** | Three unchanged Mac-built CLIs that use Foundation, libdispatch and (one of them) the Swift runtime match the reference Mac on frozen inputs: one project-owned ObjC tool, one project-owned Swift tool with `async`/`await`, one upstream open-source Swift CLI release binary. Includes files, defaults, JSON/plist, threads, a timer and an HTTPS fetch from a guest-local server. | Removing one Foundation class export makes the affected tool fail with `T0 UNSUPPORTED` naming it, not a wrong answer. | The runtime stack below AppKit is real. |
| **G7 First pixels** | A project-owned Mac-built CG/CoreText/ImageIO renderer produces PNGs matching Mac captures within the E03 tolerance on a frozen set (paths, gradients, images, text in Latin, CJK, Arabic); the compositor shows a window from a guest client on the virtio-gpu display. | A one-glyph shaping change and a one-pixel-row shift both fail the comparator. | 2D drawing and display path exist. |
| **G8 First GUI app** | An unchanged project-owned AppKit app built by Xcode on a Mac, loaded from a compiled nib: launches, shows a window and main menu, takes typing and clicks through replayed input, opens and saves a file, quits cleanly. Accessibility tree and screenshots match the reference within tolerance. | Same app with a corrupted nib fails visibly; an injected wrong event target is caught. | One real AppKit app runs. |
| **G9 Third-party apps** | Three unchanged open-source Mac apps from upstream release archives (chosen in E01; at least one SwiftUI, one document-based with a text view) complete a scripted workflow each, plus a holdout app the implementers never saw. | A fourth app with a known-missing framework reports the missing symbols, not a hang or crash loop. | Compatibility generalizes past our own app. |
| **G10 GPU app** | An unchanged Metal sample (project-owned, Xcode-built) and one upstream Metal-using app render frames matching Mac within tolerance through Venus on a GPU host and through software Vulkan. | A miscompiled shader (one flipped operand in the AIR→SPIR-V pass) is caught by the frame comparator. | Metal and Core Animation on a GPU. |
| **G11 Browser-class app** | An unchanged project-owned WKWebView browser shell (Xcode-built) and one upstream app embedding WKWebView load a frozen local site corpus, pass a frozen WPT subset and a JavaScriptCore API test, over TLS to a guest-local server. | A tampered certificate is rejected; a WPT holdout is graded blind. | Web content in apps. |
| **G12 Desktop session** | Boot to login, Tirol shell, launch five apps from the G9/G10/G11 set side by side, copy and paste and drag between them, open/save panels, install an app from a `.dmg` and one from a `.pkg`, prefs persist across reboot, update with rollback, on an arm64 Linux host with KVM. | Power cut during update recovers to the previous image; a sandboxed app cannot read another app's container. | A usable desktop on Linux hosts. |
| G5 (v1) | Installable preview on named physical hardware | as v1 | Hardware, after G12 |

```
G3 ─┬─ G6 ─┬─ G8 ─┬─ G9 ─┬─ G11 ─┐
    │      │      │      └─ G10 ─┼─ G12 ── G5 (hardware)
    └──────┴─ G7 ─┘                │
                            (G10 is not required by G12 unless a G9 app needs Metal)
```

## 4. Tickets

`plan/v2/tasks.json` holds every ticket in the v1 schema (`id`, `track`, `title`, `needs`, `owns`, `work`, `accept`) plus:

- `layer`: 0–11 or `eval`, as in the table above;
- `positive`: the case that must pass;
- `negative`: the control that must fail before the fix and fail when the change is reverted or broken;
- `base`: what the ticket starts from and its license, e.g. `Apple objc4 (APSL-2.0)`, or `original (Apache-2.0)`. Ticket acceptance for imports requires a pinned revision, `PROVENANCE.json` and notices (I01).

Exclusive paths are new top-level directories (`frameworks/`, `system/`, `desktop/`, `packaging/`) or new subdirectories of v1 trees; none overlaps a v1 `owns` path. Tracks: `v2-core` on the path to G8, `v2-feature` for the rest, `v2-gate` for evaluator tickets.

128 tickets: 66 start from an imported base, 62 are original. Run the check in the PR description to validate IDs, needs, paths and cycles against v1.

## 5. Scale and risk, honestly

"Code is free" changes the cost of typing, not of knowing what correct is. In v1 the swarm merged about 20 tickets in its first hours because each one had a crisp contract and a reference. v2 layers are wider and their truth is behavioral: a button that draws one pixel off or a run loop that fires a timer late passes no unit test and fails real apps. The rate limit moves to reference capture on a Mac, independent evaluation, review, and the few invariants that need one owner (the Objective-C runtime, the run loop, the window server protocol, the Metal command model).

**What is realistic**

| Horizon | With the swarm at v1 pace | Honest caveat |
|---|---|---|
| **Days** (this week) | Rungs 1–6: boot logo, G1–G3, Darling's libSystem on Tirol, an interactive shell. E01/E04 demand matrix. Kernel breadth K01–K05. I02/I03 measure how much of Darling's and Apple's userland builds for arm64 and runs. | Depends on the open v1 PRs (B01, B05, C05, F01–F04) landing. Darling's arm64 readiness is the first unknown. |
| **Weeks** (2–6) | Rungs 7–13: ObjC and Swift hello, G6, a window, G7, AppKit hello world, G8. | AppKit fidelity beyond the demo set is thin. Performance only on an arm64 KVM host. |
| **Months** (2–6) | Rungs 14–18: third-party apps, G9, Metal on Indium (G10), WebKit (G11), the desktop session (G12). | Each third-party app surfaces dozens of long-tail divergences. SwiftUI and WebKit's platform layer are each months of fidelity work. |
| **Beyond** | Broad "most Mac apps work" | Open-ended. Wine took 15 years to 1.0 and Darling has worked on macOS GUI support for over a decade. We should expect a curated, measured compatibility list, not general compatibility, and publish per-app results. |

**Hardest layers**

1. **Metal and QuartzCore.** Apps ship compiled shaders as AIR (Apple's LLVM-based IR) in `.metallib`. Darling's Iridium (0BSD) translates AIR to SPIR-V, and mslc (MIT, early) compiles MSL source, but neither has been proven on a broad shader corpus. The Metal resource, argument-buffer and synchronization model maps onto Vulkan imperfectly. Core Animation timing and compositing must match closely enough for screenshots. M05 is a research spike with a kill criterion; G10 is off G12's required path unless target apps need it.
2. **AppKit fidelity.** Thousands of classes whose behavior is specified by the shipping system, not by documents: responder chain, cell drawing, layout passes, text input, key-view loops, undo. Metrics and drawing differ from any existing open implementation. GNUstep and Cocotron cover much of the API but not Apple's metrics and drawing. Only demand ranking and relentless reference capture keep this bounded.
3. **SwiftUI.** ABI-stable Swift metadata and mangled symbols, an undocumented attribute graph and diffing model, tight coupling to Combine and AppKit hosting. OpenSwiftUI and OpenAttributeGraph (MIT) help on API, not on binary compatibility with Apple's metadata.
4. **WebKit.** Building it for our frameworks is a port in its own right: the platform layer on our CG, CoreText and QuartzCore, the process model over XPC, JIT on our VM, and the sandbox.
5. **Code signing and the sandbox.** arm64 macOS requires every page of code to be signed; apps carry entitlements; App Sandbox and hardened runtime change syscall behavior. We validate and record signatures and enforce a policy we define, but we cannot be Apple's trust chain: notarization, Gatekeeper and Apple ID services stay out. Sandboxed apps expect container redirection and a powerbox for open/save panels.
6. **Reuse fit.** Darling's userland was built for x86_64 on Linux. Its arm64 readiness and its assumptions about darlingserver are unmeasured. I02 is a spike with a comparison in I03, so a poor fit costs days, not weeks.
7. **Host speed.** Native speed needs an arm64 Linux host with KVM (cloud Graviton/Ampere metal, or Linux on Apple silicon). On x86_64 hosts QEMU TCG is 5–20× slower: fine for CI, poor for a desktop. K13 decides whether an x86_64 guest profile running the x86_64 slice of universal binaries is worth a second kernel port.

**Other risks**

- *Reference access.* Every gate needs Mac captures. v1 C01 uses a Limrun macOS VM; if that stays unavailable, G6–G12 can be built but not passed.
- *Fonts and look.* No Apple fonts or artwork: metric-compatible open fonts change line breaks, so text-layout comparisons need font-independent checks or Mac captures with the same open fonts installed. Open fonts are OFL-1.1, now allowed.
- *ABI drift.* Each macOS release changes metadata and private contracts between frameworks. Pin one reference profile (as v1 does) and version everything.
- *Rights in app corpus.* Only apps whose licenses allow our use enter the corpus (A11 rules); no App Store downloads.
- *Product claim.* A compatibility layer for Mac apps is a legal and commercial question beyond licensing (trademarks, Apple's SLA terms for apps that require macOS). Before any public claim, counsel reviews; this plan makes no legal conclusion.

## 6. Licensing

Decided by Mohamed: any open-source license. Details in `licensing-options.md`. In short:

- **Tirol's own code stays Apache-2.0** (recommended). It is the one license that can go into APSL, LGPL, MPL and GPL components alike. A project-wide GPL-3 relicense would stop Tirol code entering Apple's APSL libraries, because APSL is GPL-incompatible.
- **Imports keep their licenses, one component per dylib or daemon.** APSL libSystem and objc4; LGPL WebKit and GNUstep; GPL-3 libxpc from Darling; MPL darling-metal and the Mozilla root store; permissive for the rest.
- **Points for counsel** before an image ships outside the company: a GPL-3 dylib linking APSL libSystem (the System Library exception), LGPL's replace-the-library duty with code signing (S04 must allow it), AGPL section 13 for hosted images, and APSL-2.0 with GPL-3.0+ files linked in one CoreFoundation binary (licensing-options.md Note 4).
- **Still excluded:** all Apple proprietary code, binaries, fonts and artwork; xnu code (OSREFERENCE clause); corecrypto; libclosure (no license terms).

## 7. First ten tickets to start

Chosen to reach the early rungs fast and to open the longest path (userland → Foundation → AppKit).

| # | ID | Rung | Why now |
|---|---|---|---|
| 1 | X09 Boot splash and screen console | 1 | The cheap visual win; only needs A01 |
| 2 | E07 Milestone demo capture | all | Every rung needs its recording and grade |
| 3 | L01 Thread-local variables in dyld | 4 | jq's first divergence (C02); G3 |
| 4 | L04 Generate libsystem_kernel | 5 | The seam where Darling's userland meets Tirol |
| 5 | I01 Import pipeline | 5 | Pinning, PROVENANCE.json and the Apple deny scan come before any import |
| 6 | I02 Build Darling's userland for Tirol | 5 | The biggest reuse bet; measures Darling's arm64 readiness first |
| 7 | K14 Console TTY and line discipline | 6 | The shell needs termios and job control |
| 8 | K01 pthread kernel support | 7–8 | Unblocks libdispatch, objc locks and all threaded code |
| 9 | E01 Freeze the v2 app corpus | 14 | Demand ranking (E04) and every GUI rung depend on it |
| 10 | X01 Guest compositor | 10 | Independent of the runtime stack; first window on X09's framebuffer |

Next in line: I03 (Apple userland comparison), E04, E03, K04, I05.
