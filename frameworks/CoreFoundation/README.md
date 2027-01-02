# R03 CoreFoundation with toll-free bridging

CoreFoundation for Tirol's Darwin userland is Darling's fork
(`upstream/darling.json`: commit `d11dc471…`, release base CF-1153.18, the same pin as I04).
It already carries the Objective-C bridge: CF objects hold their NS class as isa,
`__CFRuntimeObjCClassTable` maps type IDs to classes, and `___CFConstantStringClassReference`
is a linker alias of `__NSCFConstantString`. swift-corelibs CF (`upstream/swift-corelibs.json`)
is a comparator only and is never shipped. Both sources are fetched and digest-checked at
check time; neither is committed.

Status: host-side evidence only. The CF dylib is not built for Darwin yet (needs
L05 libc headers, R01 objc, R02 libdispatch, R04 ICU); no guest run, no Mac capture.

## Run

```sh
sh frameworks/CoreFoundation/check.sh     # prints R03 CHECK PASS last
```

Needs git, python3, clang 19 (Mach-O arm64 and ObjC codegen, no SDK), llvm-nm, a host `cc`
and network for the first fetch. `R03_UPSTREAM=` / `R03_COMPARATOR=` reuse checkouts;
`R03_CLANG_RESOURCE=<dir>` passes `-resource-dir` to an unwrapped clang.

## What is here

| Path | What |
|---|---|
| `upstream/` | the two pins and `fetch.sh PIN DST` (fetch + content digest) |
| `tools/extract_darling.py`, `vectors/darling-facts.json` | facts read from pinned Darling CF: 11 fixed type IDs, CFRuntimeBase info bits, CFString flag bits, literal info `0x7c8`, class table 1024, 147 ObjC dispatch sites, 13 toll-free pairs (fallback `__NSCFType`) |
| `tools/extract_upstream.py`, `vectors/swift-corelibs-facts.json`, `tools/compare_bases.py` | the comparator's facts, and a check that every fact both share agrees |
| `LICENSE-MAP.json`, `tools/licence_map.py` | per-file SPDX map of pinned Darling CF generated from headers (655 files: 116 APSL-2.0, 25 GPL-3.0-or-later, 6 LGPL-2.x-or-later, 3 MIT, 505 MPL-2.0 default); `copyleft_to_review` lists the GNU files to swap if counsel asks, `flags` the files with a copyright line but no licence text; check fails on drift |
| `vectors/cfstring-layout.json`, `tools/cfstring_check.py`, `tools/mutate.py` | constant CFString (`CFSTR`) record: 32 bytes in `__DATA,__cfstring`, isa → `___CFConstantStringClassReference`, flags `0x7c8` (8-bit) / `0x7d0` (UTF-16), derived from the facts and checked against clang's output; mutants as negative controls |
| `probe/` | Mac-buildable C probe: CFString, CFArray, CFDictionary, CFRunLoop timers, CFPropertyList XML and binary round trips; deterministic output |
| `vectors/probe-imports.json`, `tools/check_probe.py` | the probe's 50 imports; each CF one must be defined (or linker-aliased) in Darling CF |
| `tools/cut_bridge.py`, `tests/bridge/` | Darling's own bridge block, cut from the pinned `CFInternal.h`, run against a stub objc runtime (R01 stand-in); its non-bridge `#else` branch must fail the same test |

## Bridge rule (Darling's)

An object goes to Objective-C when it is a tagged pointer, or its isa is neither 0, the
constant-string class, nor the class registered for the type ID in its info word.
CF's own objects, including `CFSTR` constants, stay on the C path.
