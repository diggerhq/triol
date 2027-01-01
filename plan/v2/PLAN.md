# Tirol v2 | From the kernel to a macOS-compatible desktop

**Goal.** Run real, unmodified macOS arm64 command-line and GUI applications on Linux hosts, inside a Tirol guest: the original Rust kernel from v1, an original Darwin-compatible userland, and open-source components where the license decision allows them. Tirol is compatible with macOS; it is not macOS. No Apple proprietary code, frameworks, binaries, apps, artwork, fonts or the Tahoe look enter Tirol under any option.

This plan extends v1 (root `PLAN.md`, gates G1–G5). It does not change v1 tickets, the running swarm or `planning/tasks.json`. The coordinator merges `plan/v2/tasks.json` into the live queue when Mohamed approves v2 and the license question.

| File | What it holds |
|---|---|
| `plan/v2/PLAN.md` | This file: architecture, layer map, gates, scale and risk, first tickets |
| `plan/v2/prior-art.md` | Open-source projects per layer, licenses verified at source, savings, risk |
| `plan/v2/licensing-options.md` | Options (a)–(d), obligations, effect on Tirol's Apache-2.0, time saved, recommendation |
| `plan/v2/tasks.json` | 90+ swarm-sized tickets in the v1 schema plus `positive`, `negative`, `license`, `layer` |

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

1. **Full guest, not a Linux-process shim.** v1 committed to an original kernel; v2 keeps it. Darling's approach (Darwin userland on the Linux kernel) is the comparator, not the plan. The guest presents the XNU trap ABI, so the Mach-O binaries and our own dylibs run unchanged.
2. **Our frameworks sit at Apple's install names and export Apple's ABI.** An unmodified app binds `_OBJC_CLASS_$_NSWindow` from `/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit`. The binding, the Objective-C metadata layout, the Swift type metadata and the C struct layouts must match. API *behavior* is what we implement from public facts. No shared cache: flat dylibs at the install paths (v1 C02 finding), with re-exports once dyld supports them (L03).
3. **Measure demand before building breadth.** E01/E04 freeze a target app corpus and rank every imported class, selector and symbol by how many target apps need it. Layer tickets implement in that order and every unimplemented entry point traps as `T0 UNSUPPORTED` (v1 `imports.stubs` rule), never a silent success.
4. **Pixels go through our compositor.** AppKit talks Wayland (plus a small Tirol protocol for macOS window semantics) to a compositor inside the guest, which scans out through virtio-gpu. A seamless mode later forwards each window to the host's Wayland session (X05).
5. **GPU through Vulkan.** Metal is implemented on Vulkan; inside the guest Vulkan reaches the host GPU through virtio-gpu Venus (Mesa) or falls back to a software Vulkan. QuartzCore composites on the same path, with a CPU fallback so GUI work never waits on the GPU.
6. **Every gate is graded by an independent evaluator against a reference Mac capture** (v1 rule). GUI evidence is screenshots with a tolerance comparator, an accessibility tree and replayed input, captured on an authorized reference Mac (Limrun macOS VM as in C01).

## 2. Layer map

"Today" is `main` at a397be9 plus open v1 PRs (1 Jan 2027). Gate IDs continue v1: G6–G12 are new.

| # | Layer | What unmodified apps need | Tirol today | v2 tickets | Gates |
|---|---|---|---|---|---|
| 0 | Kernel: XNU syscalls and Mach | ~500 BSD calls, ~60 Mach traps, MIG subsystems (task, thread, vm, host), ports and rights, pthread kernel (`bsdthread_*`, workq, ulock), kqueue with `EVFILT_MACHPORT` and workloops, signals and Mach exceptions, commpage, VFS with Darwin metadata, sockets, IOKit user clients, code-signing state | Boot (A01), traps (A07), MMU (B01, open), 3 BSD calls (B02), task launcher (B05, open); F01 VFS, F02 VM info, F03 threads, F04 Mach IPC in flight | K01–K13 | G6 (CLI), G8 |
| 1 | dyld and libSystem | Chained fixups, TLV, re-exports, `@rpath`, `dlopen`, image notifiers for objc; libSystem umbrella: libc with `$UNIX2003`/`$INODE64` variants and Darwin struct layouts, pthread ABI (static initializers), malloc zones, libm, os_log, notify, libinfo, xpc, copyfile | A12 link plan, C03 host loader, C05 startup (open); C04 flat libSystem with 4 exports; first jq divergence is TLS (C02) | L01–L16 | G3 (v1), G6 |
| 2 | libdispatch and libobjc | Apple-ABI Objective-C runtime (class_ro_t, relative method lists, tagged pointers, non-pointer isa, ARC entry points, `objc_msgSend`), blocks runtime, libdispatch on workq/kevent, Swift runtime and OS overlays | Nothing | R01–R05, L15–L16 | G6 |
| 3 | CoreFoundation and Foundation | CF with toll-free bridging, ICU as `libicucore`, Foundation classes, run loops, bundles, defaults, keyed archives (nib format), plist, URL loading | Nothing | N01–N09 | G6 |
| 4 | Security and networking | CommonCrypto, Security (SecItem keychain, SecTrust, SecCode), TLS, CFNetwork/URLSession, Network.framework, SystemConfiguration, dns_sd | Nothing (F10 networking driver is optional in v1) | S01–S05, K06 | G6, G11 |
| 5 | CoreGraphics, CoreText, ImageIO | CGContext/CGPath/CGImage/CGColorSpace, color management, CoreText layout and font fallback, ImageIO codecs, IOSurface, CGPDF | Nothing | Q01–Q07 | G7 |
| 6 | QuartzCore and Metal | CALayer tree, transactions, implicit animation, CAMetalLayer; Metal API on Vulkan; AIR (metallib) to SPIR-V; MetalKit; virtio-gpu Venus and software Vulkan | Nothing | M01–M08 | G7, G10 |
| 7 | AppKit, then SwiftUI | NSApplication/NSWindow/NSView, nib loading, controls, text system, tables, menus, Auto Layout, documents and panels, pasteboard, appearance, accessibility; Combine; SwiftUI ABI, view graph, controls | H04 in v1 ("one GUI path") is a placeholder; nothing built | U01–U17 | G8, G9 |
| 8 | WebKit | JavaScriptCore framework API, WKWebView with its process model, networking and storage | Nothing | W01–W05 | G11 |
| 9 | Window server and compositor | Compositor in the guest, Wayland client for AppKit with window levels, menu bar, sheets; input, keyboard layouts, IME; HiDPI and `CGDisplay`/`NSScreen`; audio | Nothing | X01–X08 | G7, G8, G12 |
| 10 | launchd and system services | Bootstrap server, launchd plists, XPC service launch, cfprefsd, notifyd, distnoted, pboard, LaunchServices and UTIs, logd, fseventsd, login session | F05 Mach RPC (feature, not started) | Y01–Y08 | G8, G12 |
| 11 | Installer, packaging and hardware | Reproducible system image, `tirol run App.app` on a Linux host, `.zip`/`.dmg`/`.pkg` install, shared folders, clipboard, updates with rollback; later physical hardware (v1 H01–H04) | H01 boot-path design (open); H03 bundles (not started) | Z01–Z06 | G12, G5 (v1) |
| — | Evaluation | App corpus, demand ranking, GUI reference capture, visual comparator, upstream test suites as guest workloads | A08 runner, A09 reference harness, C01/D01 captures | E01–E06 | all |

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
- `license`: `none` (the plan is the same under every option), or the options that change the ticket, e.g. `b-faster` (LGPL shortens it), `c-faster`, `b-required` (cannot ship as scoped without b; a fallback ticket exists). Tickets marked `decision` wait for Mohamed's answer.

Exclusive paths are new top-level directories (`frameworks/`, `system/`, `desktop/`, `packaging/`) or new subdirectories of v1 trees; none overlaps a v1 `owns` path. Tracks: `v2-core` on the path to G8, `v2-feature` for the rest, `v2-gate` for evaluator tickets.

Counts and the critical path are in the tasks file header; run the checks in the PR description to validate IDs, needs, paths and cycles against v1.

## 5. Scale and risk, honestly

"Code is free" changes the cost of typing, not of knowing what correct is. In v1 the swarm merged about 20 tickets in its first hours because each one had a crisp contract and a reference. v2 layers are wider and their truth is behavioral: a button that draws one pixel off or a run loop that fires a timer late passes no unit test and fails real apps. The rate limit moves to reference capture on a Mac, independent evaluation, review, and the few invariants that need one owner (the Objective-C runtime, the run loop, the window server protocol, the Metal command model).

**What is realistic**

| Horizon | With the swarm at v1 pace | Honest caveat |
|---|---|---|
| **Days** (this week) | E01/E04 demand matrix over ~20 target apps; kernel breadth K01–K05; dyld TLV and re-exports; libc, pthread, malloc built from permissive bases; objc runtime loading Apple metadata for a hello-world; CoreFoundation and libdispatch building for the target; software-rendered CG context producing first PNGs on the host. | Nothing GUI runs in the guest yet. Mac reference capture gates the claims. |
| **Weeks** (2–6) | G6 Foundation CLI. G7 first pixels. G8 first project-owned AppKit app with a nib, controls, menu, open/save. Compositor and input in the guest. Swift runtime and overlays. | AppKit fidelity beyond the demo set is thin. Performance only on an arm64 KVM host. |
| **Months** (2–6) | G9 three open-source apps incl. one SwiftUI; G11 browser-class under option (b) (WebKit); G12 desktop session; G10 Metal on a GPU host. | Each third-party app surfaces dozens of long-tail divergences; SwiftUI and Metal are each months of fidelity work. Under option (a) G11 depends on a less mature engine and slips. |
| **Beyond** | Broad "most Mac apps work" | Open-ended. Wine took 15 years to 1.0 and Darling has worked on macOS GUI support for over a decade. We should expect a curated, measured compatibility list, not general compatibility, and publish per-app results. |

**Hardest layers**

1. **Metal and QuartzCore.** Apps ship compiled shaders as AIR (Apple's LLVM-based IR) in `.metallib`; no mature open AIR→SPIR-V translator exists, and runtime MSL compilation needs an MSL front end. The Metal resource, argument-buffer and synchronization model maps onto Vulkan imperfectly. Core Animation timing and compositing must match closely enough for screenshots. M05 is a research spike with a kill criterion; G10 is off G12's required path unless target apps need it.
2. **AppKit fidelity.** Thousands of classes whose behavior is specified by the shipping system, not by documents: responder chain, cell drawing, layout passes, text input, key-view loops, undo. Metrics and drawing differ from any existing open implementation. Only demand ranking and relentless reference capture keep this bounded.
3. **SwiftUI.** ABI-stable Swift metadata and mangled symbols, an undocumented attribute graph and diffing model, tight coupling to Combine and AppKit hosting. Reimplementation from behavior only; OpenSwiftUI-style prior art helps on API, not on binary compatibility.
4. **WebKit.** Building it for our frameworks is a port in its own right (platform layer, process model, JIT on our VM, sandbox). Licensing decides between WebKit (needs LGPL, option b) and a less mature permissive engine.
5. **Code signing and the sandbox.** arm64 macOS requires every page of code to be signed; apps carry entitlements; App Sandbox and hardened runtime change syscall behavior. We validate and record signatures and enforce a policy we define, but we cannot be Apple's trust chain: notarization, Gatekeeper and Apple ID services stay out. Sandboxed apps expect container redirection and a powerbox for open/save panels.
6. **Host speed.** Native speed needs an arm64 Linux host with KVM (cloud Graviton/Ampere metal, or Linux on Apple silicon). On x86_64 hosts QEMU TCG is 5–20× slower: fine for CI, poor for a desktop. K13 decides whether an x86_64 guest profile running the x86_64 slice of universal binaries is worth a second kernel port.

**Other risks**

- *Reference access.* Every gate needs Mac captures. v1 C01 uses a Limrun macOS VM; if that stays unavailable, G6–G12 can be built but not passed.
- *Fonts and look.* No Apple fonts or artwork: metric-compatible open fonts change line breaks, so text-layout comparisons need font-independent checks or Mac captures with the same open fonts installed. Open fonts are mostly OFL-1.1, which is not on the allowlist (see licensing option e).
- *ABI drift.* Each macOS release changes metadata and private contracts between frameworks. Pin one reference profile (as v1 does) and version everything.
- *Rights in app corpus.* Only apps whose licenses allow our use enter the corpus (A11 rules); no App Store downloads.
- *Product claim.* A compatibility layer for Mac apps is a legal and commercial question beyond licensing (trademarks, Apple's SLA terms for apps that require macOS). Before any public claim, counsel reviews; this plan makes no legal conclusion.

## 6. Licensing

The full analysis is in `licensing-options.md`; this plan does not assume the answer. Every ticket whose scope changes with the answer is marked in `tasks.json`, and every such ticket has a path under option (a). In short:

- (a) **stay permissive**: everything is possible; Foundation/AppKit start from Cocotron (MIT) and original code; WebKit is replaced by a less mature engine or waits.
- (b) **add LGPL as separately linked libraries**: unlocks GNUstep (base, gui, back), WebKit's WebCore and JavaScriptCore, Cairo; Tirol stays Apache-2.0.
- (c) **add APSL-2.0**: unlocks Apple's own objc4, dyld, Libc, libmalloc, CF-Lite, launchd-era sources; file-level copyleft with network-use clause; Tirol stays Apache-2.0 outside those files.
- (d) **add GPL**: unlocks Darling's GPL parts and GPL compositors; the combined system becomes GPL-3.0.

## 7. First ten tickets to start

Chosen to be license-independent, unblocked by today's v1 state or one merge away, and to shorten the longest path (runtime → Foundation → AppKit).

| # | ID | Why now |
|---|---|---|
| 1 | E01 Freeze the v2 app corpus | Everything is ranked by it |
| 2 | E04 Rank API demand | Turns the corpus into ordered work |
| 3 | E03 Visual comparator and input replay | Every GUI gate depends on it; pure host work |
| 4 | L01 Thread-local variables in dyld | First jq divergence (C02); needed by all Swift code |
| 5 | K01 pthread kernel support | Unblocks libdispatch, objc locks and every threaded app |
| 6 | L05 Darwin libc from permissive bases | Breadth of libSystem; unblocks CF and ICU |
| 7 | R01 Apple-ABI Objective-C runtime | Longest chain; single owner invariant |
| 8 | R02 libdispatch for the Tirol kernel | Apache-2.0 upstream; long pole for Foundation |
| 9 | Q01 CoreGraphics 2D on a permissive rasterizer | Can be built and golden-tested on the host immediately |
| 10 | X01 Guest compositor on virtio-gpu | Independent of the runtime stack; unblocks G7 |
