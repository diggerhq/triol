# R03 CoreFoundation with toll-free bridging

CoreFoundation for Tirol's Darwin userland, taken from swift-corelibs-foundation
(`upstream/pin.json`: commit `f3a7a343…`, tag swift-6.2.4-RELEASE, Apache-2.0 WITH
Swift-exception) and patched so CF objects and Objective-C objects share one class
table. The upstream source is fetched and digest-checked at check time; it is never
committed.

Status: host-side evidence only. The CF dylib is not built for Darwin yet (needs
L05 libc headers, R01 objc, R02 libdispatch, R04 ICU); no guest run, no Mac capture.

## Run

```sh
sh frameworks/CoreFoundation/check.sh     # prints R03 CHECK PASS last
```

Needs git, python3, clang 19 (Mach-O arm64 and ObjC codegen, no SDK), llvm-nm, a host `cc`
and network for the first fetch. `R03_UPSTREAM=<checkout>` reuses a checkout;
`R03_CLANG_RESOURCE=<dir>` passes `-resource-dir` to an unwrapped clang.

## What is here

| Path | What |
|---|---|
| `upstream/` | pin and `fetch.sh` (fetch + content digest) |
| `tools/extract_upstream.py`, `vectors/upstream-facts.json` | ABI facts read from the pinned source: 56 runtime type IDs, CFRuntimeBase info bits, CFString flag bits, class-table size 1024, 170 ObjC dispatch sites |
| `vectors/cfstring-layout.json`, `tools/cfstring_check.py` | constant CFString (`CFSTR`) record layout: 32 bytes in `__DATA,__cfstring`, isa → `___CFConstantStringClassReference`, flags `0x7c8` (8-bit, `__TEXT,__cstring`) / `0x7d0` (UTF-16, `__TEXT,__ustring`), derived from the facts and checked against clang's output |
| `tools/mutate.py` | negative-control mutants of a CFSTR record |
| `bridge/` | `CFTirolBridge.h` (real `CF_IS_OBJC` and `CF_OBJC_FUNCDISPATCHV` for CF built as Objective-C, no ARC), declared selectors, the toll-free class table |
| `patches/0001-tirol-objc-bridge.patch` | switches upstream `CFInternal.h` to the bridge and registers the classes in `__CFInitialize` when `TIROL_CF_OBJC_BRIDGE` is set |
| `vectors/toll-free.json`, `tools/check_bridge.py` | the 12 toll-free pairs; table in source must equal the vector |
| `probe/` | Mac-buildable C probe: CFString, CFArray, CFDictionary, CFRunLoop timers, CFPropertyList XML and binary round trips; deterministic output |
| `vectors/probe-imports.json`, `tools/check_probe.py` | the probe's 50 imports; each CF one must be defined upstream |
| `tests/bridge/` | dispatch test with stub objc runtime (R01 stand-in) |

## Bridge rule

An object is sent to Objective-C when it is a tagged pointer, or its isa is neither the
class registered for its CF type ID nor the constant-string class. CF's own objects,
including `CFSTR` constants, stay on the C path.
