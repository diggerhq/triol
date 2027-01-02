# runtime/swift — L15 Swift runtime for arm64-apple-macosx

Builds `libswiftCore.dylib` and `libswiftSwiftOnoneSupport.dylib` (installed as
`/usr/lib/swift/*.dylib`) from swiftlang/swift `swift-6.4.4-RELEASE`, with
Objective-C interop, cross-compiled on a Linux x86_64 host. The default build
excludes concurrency, overlays and StringProcessing.

No Apple SDK is used. The sysroot is built from pinned apple-oss-distributions
headers (`tools/mksysroot.sh`), and the default build uses link-time TBD stubs
(`tests/stubs/tbd`, from `tools/mktbd.py`). Nothing upstream is committed:
`tools/build.sh` fetches everything at the commits in `pins.tsv`.

```sh
tools/build.sh          # fetch pinned sources, build into ./work (git-ignored)
./check.sh              # host checks + negative controls; ends "CHECK PASS: L15"
```

Host needs: git curl cmake (>= 3.29) ninja perl ed unifdef python3, LLVM
`ld64.lld` and `llvm-install-name-tool`/`llvm-otool`/`llvm-nm` (LLVM 19 tested),
and `libncursesw.so.6`. The swift.org toolchain's own lld has no Mach-O support.

## Optional Darwin concurrency build

After a successful L15 build, supply its cache, a guest root and a new
output directory. Keep the cache and provider tree available while using
the output. The separate sysroot uses the cached headers and links to real
guest dylibs. It needs `usr/lib/{libSystem.B,libobjc.A,libc++.1,libc++abi}.dylib`
and `usr/lib/system/*.dylib`, including libdispatch and all libSystem
reexports. Use the signed ARM64 provider tree from the strict guest build.

```sh
tools/concurrency.sh "$cache" "$guest" "$out"
tools/check-concurrency.sh "$cache" "$out"
```

The build uses the pinned Apple arm64 cache, enables
`SwiftCore_ENABLE_CONCURRENCY` with the dispatch executor, and passes
the actual dispatch library to CMake's `dispatch_IMPLIB` lookup.
It installs Swift Core and the native `_Concurrency` module and dylib
under `$out/install/lib/swift`. Compiler resources are under `$out/res`.
Configure and build logs are in `$out/logs`. Set `JOBS` to change the
default parallelism of six.

The host check compiles an async iterator client, requires its link to
fail without the concurrency library and verifies the successful link's
task allocation binding. It checks the dispatch load command. Runtime
scheduling and guest execution remain untested.

## ARM64 relocation and availability checks

The pinned Swift compiler can emit static arrays containing a reference to
the absolute symbol `__swiftImmortalRefCount`. LLD 19 and 21 emit a rebase
for that constant. Sliding it would change the count. The frontend option
`-disable-readonly-static-objects` uses runtime initialization instead.
The loader still rejects unsupported tagged pointers.

Core privately links the pinned LLVM compiler-rt `os_version_check.c` for
the single and dual platform checks. The link-only libSystem declaration
lists the additional dependencies of this object. The implementation can
call libxpc through the libSystem re-export. Darling libxpc has a fallback
version when its sysctl query fails, so an availability result alone cannot
verify guest version reporting.

## What check.sh proves (host, static)

| id | check |
|---|---|
| P1 | every source is at its pinned commit |
| P2 | arm64 dylibs, LC_BUILD_VERSION macOS 27.0, zippered with Mac Catalyst |
| P3 | install names `/usr/lib/swift/…`, compatibility version 1.0.0 (what Mac-built apps record; dyld refuses lower) |
| P4 | load commands are exactly libobjc.A, libc++.1, libSystem.B (+ libswiftCore for Onone) |
| P5 | ObjC interop: `_TtCs12_SwiftObject` ObjC class, `swift_unknownObject*`, `__objc_imageinfo` |
| P6 | exports equal upstream's macOS arm64 ABI baseline (`test/abi`, with its Added/Removed lists) except `tests/abi-known-missing.tsv` |
| P7 | the positive test CLI (`tests/cli/main.swift`) links for arm64-apple-macosx, and every symbol it binds from libswiftCore is exported |
| P8 | no decoded chained rebase targets the absolute immortal reference count |
| P9 | both platform helpers are private text definitions |
| N5 | a decoded rebase redirected to the refcount is rejected |
| N1–N4 | the checks reject an `@rpath` install name, a wrong dependency set, one dropped ABI symbol, one unresolved runtime import |

## Blocked (needs a Darwin guest or the reference Mac)

- Running the CLI and comparing stdout with the Mac (`tests/vector.json`, `P-cli`).
- The load-time ABI-version refusal (`N-abi-version`). In 6.4.4 on Mach-O the
  runtime has no section metadata version number to check: it finds metadata by
  `__swift5_*` section names (`stdlib/public/runtime/ImageInspectionMachO.cpp`),
  and `CurrentSectionMetadataVersion` is only compared on ELF/COFF
  (`ImageInspectionCommon.cpp:40`). On Darwin a mismatched runtime is refused by
  dyld's compatibility-version check (P3 covers the static half) and by objc4's
  Swift ABI-stable class bit. A guest test needs dyld (K tickets) and R01.
- T0 UNSUPPORTED traps for unimplemented entry points: needs the guest.

## Build deviations from Apple's vendor cache

Backtracing off (its macOS crash handler needs MIG-generated mach headers),
stdlib tracing off (os_signpost), optimization remarks off, runtime function
counters off (the shipped baseline has none). CMake policy CMP0195 NEW (CMake 4).
The test CLI passes `-Xcc -fmodule-map-file=<resource-dir>/shims/module.modulemap`:
with an `SDKSettings.json` in the sysroot, clang turns off subdirectory
module-map search, so `SwiftShims` is not found otherwise.

## Stubs (test configuration only)

- `tests/stubs/Foundation/Foundation.h`: declarations-only Foundation (N01 stand-in)
- `tests/stubs/tbd/*.tbd`: libSystem.B, libc++.1 (L08) and libobjc.A (R01) link stand-ins
- objc4-951.7 public headers in the sysroot: R01 headers stand-in
- CF-1153.18 public headers in the sysroot: CoreFoundation headers stand-in

Provenance, licenses and unknowns: `PROVENANCE.json`.
