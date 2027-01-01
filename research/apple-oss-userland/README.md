# I03 · Apple OSS arm64 release probes

Claimed for Mohamed by worker/I03 on 9f593cc. Partial, **blocked for guest evaluation**.
Two clean Linux builds reproduced one Libc object, four libplatform objects and a probe dylib byte for
byte. No complete library built. All 11 Tirol load and G3 results are blocked.
No guest or reference run, T0 unsupported-path evidence or gate claim.

## Reproduce

Use Python 3.10+, curl, unwrapped clang, ld64.lld, llvm-nm and llvm-objdump
(LLVM 21.1.8). Run from this directory with a fresh output path outside the checkout.

```sh
out=$(mktemp -d)/build
python3 -IB spike.py build "$out"
python3 -IB check.py "$out"
```

Only the build needs network access. It downloads individual SHA-256 pinned files
from apple-oss-distributions at the commits in sources.json. The release tags
are independent samples, not a matched OS release. No SDK, xnu or binary inputs.
I01 imports each scratch subset using --source, scanning before compilation.
Shared license texts come from pinned Libc (APSL) and libplatform (Apache).
Inspect *.import.json, third_party/*/{NOTICE,PROVENANCE.json,SPDX.json} and
*.log in the output directory. Keep those local. table.json is the condensed
build log with first diagnostics, unit licenses, tool versions and artifact hashes.
Licenses apply to sampled files only.

The offline check compares actual thin arm64 objects, exports, load command,
hashes and the regenerated table to this checkout. A different toolchain or
L04 revision can change the hashes. Controls omit Libc-bsearch.o and libplatform-getenv.o
in turn from both artifact and manifest, then restore each while claiming
a full build. Both mutations must fail for each library.

Before fetching, the compiler search list for C, C++ and Objective-C++ must
contain only Clang resource headers. The offline check injects a temporary
stdlib.h via C_INCLUDE_PATH, which a C++-only preflight misses. To reproduce
the rejection directly, run `C_INCLUDE_PATH=/usr/include python3 -IB spike.py build "$(mktemp -d)/bad"`
on Linux with /usr/include present. Expect `Unexpected host include paths for c`.

## First divergence by release

These are translation-unit probes. A missing header means it is absent from
the selected inputs, not necessarily absent from upstream.

| Component | Build observation |
|---|---|
| Libc | BSD-3-Clause bsearch.c links. collections_map.c needs os/collections_map.h |
| libpthread | pthread.c needs mach/port.h |
| libmalloc | internal.h needs OS_ATOMIC_CONFIG_MEMORY_ORDER_DEPENDENCY and malloc/_ptrcheck.h |
| libplatform | Four objects link. Startup needs AppleFeatures/AppleFeatures.h |
| objc4 | Objective-C++ needs cstdint |
| dyld | dyldMain.cpp needs string.h |
| Libsystem | I01 denies init.c for OSREFERENCE terms. Never compiled |
| CF | With CFBase.h staged, needs TargetConditionals.h |
| Security | SecBase.c needs Availability.h |
| configd | CategoryManagerInternal.h needs SystemConfiguration/SCPrivate.h |
| launchd-842 | core.c needs config.h. The upstream header lacks an explicit grant in its header and was left out pending review |

The [PureDarwin recipe](https://github.com/PureDarwin/PureDarwin/blob/d475298d49e98a2bcded2588d2fbe5bfbfacdb0a/src/Libraries/libSystem/libplatform/CMakeLists.txt)
and [Darling recipe](https://github.com/darlinghq/darling-libplatform/blob/cbdffc071fcf02f653068c6fa233b1af06b1622c/CMakeLists.txt)
supply port-specific arm64 string code. Here clang targets arm64-apple-macos14
with freestanding, no-builtin compilation and Apple's generic C variants.
Original include/ declarations apply only to the five linked units. For Libc
bsearch.c, sys/cdefs.h suppresses the FreeBSD ID and stdlib.h includes
Clang's freestanding stddef.h. Both _bsearch and the blocks variant _bsearch_b
must be exported by the object and dylib. For libplatform the headers route
_simple_getenv to _platform_strlen. The other exports are _platform_memcmp
and _platform_strcmp. The link uses L04's real build function and forces a
load command via -needed_library. None of the six exports calls L04.

Next I03 work needs an audited open Darwin header set, build configuration
and an independently licensed Libsystem initializer. A complete dependency
closure must precede C05 integration. Compare loads_on_tirol and g3_cli
with I02 on the same unchanged jq and coordinator-held holdout cases.
I02 also reports blocked guest rows. No substitute inputs were graded.
