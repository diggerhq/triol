# Tirol v2: licensing

## Decision (Mohamed Habib, 2027-01-01 01:41 UTC)

Any open-source license is allowed, including GPL, and Tirol itself may be relicensed. The plan therefore builds directly on the best prior art: Darling (GPL-3 and mixed), GNUstep (LGPL), Apple's APSL and Apache releases, WebKit (LGPL and BSD), Mesa (MIT), and the rest in `prior-art.md`. The coordinator records this in `docs/decisions.md`; this plan does not edit v1 files.

Unchanged:

- No Apple proprietary code, frameworks, binaries, apps, artwork, fonts or Tahoe look. These are not open source. I01's deny scan enforces this, including files under `APPLE_DRIVER_LICENSE` that PureDarwin ships.
- Every import is pinned (commit or release hash) and carries a `PROVENANCE.json` record and its notices (I01).
- xnu stays a reference and is not copied. Its `APPLE_OSREFERENCE_LICENSE_HEADER` adds a field-of-use restriction to APSL, and Tirol's kernel is original Rust anyway.

This is engineering analysis, not legal advice. The two points marked for a lawyer below should get one before the first image ships outside the company.

## Recommendation: Tirol's license

**Keep Tirol's original code under Apache-2.0. Ship the image as an aggregate in which each component keeps its upstream license. Do not relicense the project to GPL-3.0.**

Reasons:

1. **APSL and GPL do not mix in one work.** The FSF lists APSL-2.0 as GPL-incompatible. The most valuable imports are APSL: objc4, dyld, Libc, libpthread, libmalloc, Security and CommonCrypto. Tirol's own code is compiled into those libraries (syscall glue, ports). If Tirol's code were GPL-3, it could not go into an APSL library. Apache-2.0 can go into APSL, LGPL, MPL and GPL components alike.
2. **The GPL parts we need are few and separable.** From Darling we would take libxpc (GPL-3.0-or-later) and possibly small tools. darlingserver and mldr exist to run on Linux and have no role on Tirol's kernel. So GPL-3 sits in a handful of dylibs and daemons, not across the project.
3. **Apps are unaffected.** Third-party Mac apps load our libraries dynamically, as they do on macOS. Keeping the LGPL and GPL parts in their own dylibs keeps that boundary clear.
4. **Relicensing later stays possible.** Moving from Apache-2.0 to GPL-3.0-or-later is a one-way step available whenever wanted. The reverse needs every contributor's consent.

If Mohamed wants a single copyleft license anyway, the choice would be GPL-3.0-or-later for the components derived from Darling. That still cannot cover the APSL libraries, so the image would be mixed either way.

## How the image is licensed

| Component (examples) | License | Rule |
|---|---|---|
| Kernel, Tirol's own frameworks and glue | Apache-2.0 | Default for original code |
| libobjc, libdyld, libsystem_c, libsystem_pthread, libsystem_malloc, Security, CommonCrypto, configd (I04 picks Apple's release or Darling's fork) | APSL-2.0, with Tirol's files Apache-2.0 | Publish the source of modified APSL files. We publish anyway: the repo is public |
| libdispatch, libplatform, launchd, mDNSResponder, BoringSSL | Apache-2.0 | None beyond notices |
| CoreFoundation (swift-corelibs) | Apache-2.0 WITH Swift-exception | Notices |
| libxpc (Darling) | GPL-3.0-or-later, own dylib | Corresponding source; see note 1 |
| Foundation and AppKit from GNUstep or darling-foundation (N01 decides) | LGPL, own dylibs | Source plus a way to replace the library; see note 2 |
| WebKit (WebCore, JavaScriptCore, WTF) | LGPL-2 and BSD-2, own dylibs | Same as above |
| darling-metal, Mozilla root store | MPL-2.0 | Modified MPL files published |
| Indium, Mesa, Skia, HarfBuzz, FreeType, libpng and others | Permissive | Notices; FTL and IJG credit lines |
| Fonts (Noto, Inter, Liberation) | OFL-1.1 | Not sold alone; renamed if modified |

**Note 1, GPL and libSystem (ask a lawyer).** A GPL-3 dylib such as libxpc links against libSystem, which is APSL. This relies on GPL-3's System Library exception: libSystem is the OS's C library, a major OS component. GPL software on macOS relies on the same reasoning, and Darling ships this combination today. Still, it is one of the two points to check with counsel.

**Note 2, LGPL and code signing (ask a lawyer).** LGPL requires that users can replace the library with a modified version. S04 (code signing) and Z04 (signed updates) must therefore allow a user-replaced system dylib to load, for example through a documented developer mode. That is a design requirement for S04, not a reason to avoid LGPL.

**Note 3, AGPL network use (ask a lawyer).** I04 chose Darling forks as the userland base, so about 30 system dylibs keep their upstream AGPL-3.0 licence (Mohamed, 2027-01-01 01:41: any licence allowed; Tirol's own code stays Apache-2.0). AGPL section 13 requires offering Corresponding Source to users who interact with a modified program over a network. Check with counsel how this applies to a hosted Tirol, such as the Azure (AZ*) and EC2 (EC*) images. It does not block development.

**Note 4, APSL and GPL-3 in one CoreFoundation binary (ask a lawyer).** R03 ships Darling's CoreFoundation (decision 2027-01-01). Its pinned sources mix APSL-2.0 files (Apple CF) with GPL-3.0-or-later files (Darling's own) and a few GPL-2.0+/LGPL-2.1+ files (GNUstep-derived), linked into one dylib. The FSF considers APSL-2.0 incompatible with the GPL. Unlike Note 1 this is not a separate library linking libSystem, so the System Library exception does not obviously apply. R03 keeps a per-file licence map (frameworks/CoreFoundation/LICENSE-MAP.json) so that the GPL files can be swapped for APSL or permissive equivalents if counsel asks. It does not block development; it gates only external shipping.

**APSL external deployment.** APSL-2.0 treats using modified code to provide services to others as deployment, which triggers the duty to publish changes. OpenComputer running customers' jobs on Tirol counts. Because the repo is public and the rule is to keep changes upstream in Git, this is met by default. I01's per-dylib license report keeps it visible.

## Time saved versus permissive-only

Against the earlier allowlist, this decision saves roughly:

| Area | Saved (pw, estimate) | Source |
|---|---|---|
| libSystem and the ObjC runtime | 60–120 | Apple objc4, dyld, Libc, libpthread, libmalloc |
| Foundation and AppKit coverage | 60–150 | GNUstep or Darling, per N01 |
| WebKit and WKWebView | months; the engine is 2000+ pw, and Ladybird would have had lower fidelity | WebKit |
| Security and crypto API | 10–20 | Apple Security, CommonCrypto |
| Fonts, codecs, text | 20–40 | HarfBuzz, FreeType, libpng family, OFL fonts |
| XPC, launchd, Metal ObjC layer | 20–40 | Darling libxpc, launchd-842, darling-metal |

These are judgment figures for ranking, not schedule commitments.

## The options, briefly

For the record, the options compared before the decision:

| Option | What it would have admitted | Status |
|---|---|---|
| (a) Permissive allowlist only | MIT, Apache, BSD, ISC, Zlib, 0BSD, Unicode | Superseded |
| (b) LGPL, separately linked | WebKit, GNUstep | Adopted |
| (c) APSL-2.0 | Apple's open-source releases | Adopted |
| (d) GPL | Darling core | Adopted for separable components; project stays Apache-2.0 (recommended) |
| (e) Wider permissive set | Swift-exception, FTL, IJG, OFL, public domain | Adopted |
| (f) MPL-2.0 | darling-metal, Mozilla CA store, Servo | Adopted |

## Decisions still open

- **PureDarwin** (decision 5 keeps it a comparator). Its open parts are now usable: its own code is MPL-2.0 OR BSD-2, and its Apple parts are APSL. The coordinator may want to update decision 5. Its `APPLE_DRIVER_LICENSE` files stay excluded.
- **Patent-pooled codecs** (H.264, HEVC, AAC) in X08. These are a patent question, not a copyright one.
