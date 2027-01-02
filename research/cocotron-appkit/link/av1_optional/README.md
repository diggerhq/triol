# AV1 discovery without VideoToolbox

This is a host reproduction of two cold lookups in
[darling-webkit 30ac25c3](https://github.com/darlinghq/darling-webkit/tree/30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1/Source).
No guest launch failure has been attributed to these calls.

GPUConnectionToWebProcess.cpp:364–369 constructs the fallback argument
of value_or eagerly. SDK disassembly for 8ec27f5f showed IPC open at
+0x20c then the in-process hardware query at +0x210 before selection.
GPUProcessCocoa.mm:149–150 seeds a different cache. The other entry point
checks an AV1 configuration. It has separate media and input prerequisites.

WebCore platform/cocoa/VideoToolboxSoftLink.cpp:36,54,58 uses a required
framework and optional functions. WTF/wtf/cocoa/SoftLinking.h:413–426,661
loads the framework once. A cold missing image reaches a release assertion
inside that load, before the symbol can return unavailable. A prior optional
miss in the same namespace consumes the once token. C05 rejects a null
symbol handle. PAL has its own loader. SDK disassembly of
UnifiedSource-3c72abbe-23.cpp.o confirms optional=false at 0x3ca0,
dlopen at 0x36fc and the load assertion at 0x3738.

At 5f4ec72d both guarded misses consumed the shared once token. A later
required VideoToolboxLibrary(false) returned null without attempting a
load. A required symbol wrapper still has a separate symbol assertion.
The corrected overlay probes the same path with RTLD_NOW independently.
On a miss it never enters WebCore's once block. On success it keeps the
image open while WebCore takes its own reference and balances the probe
with dlclose. A previous optional miss by another caller remains cached.

## Reproduce

From this directory on Linux with Clang 21.1.8, C++20 and Python 3, point
WK at the pinned WebKit root and use a new OUT.

```sh
python3 -IB check.py "$WK" "$OUT"
```

The test extracts both function bodies, caches, soft-link declarations
and definitions from digest-checked sources. Clang reads the original and
overlay through the virtual filesystem. The host fixture substitutes
single-thread dispatch, a loader, input validation and a minimal profile
dictionary. It never decodes video or installs a framework. Keep generated
source and binaries local.

Each variant runs five hardware and sixteen validation cases in fresh
processes. Both stock cold misses must reach the required assertion
(exit 80). Guarded misses must return false or nullopt without dlsym.
Both variants exercise a prior optional miss, missing function, supported
and unsupported outcomes. The hardware test seeds the outer cache and
queries the in-process cache twice. Validation checks invalid records and
levels before lookup, missing dictionary, unsupported profile, each missing
required constant and the optional HDR limit. Four more guarded runs call
the required loader after each absent-image return. With the image still
absent the later assertion fires (exit 82). Simulated later availability
succeeds on a fresh open. A successful cold probe must leave exactly one
shared reference. All 46 checks passed locally.

## SDK comparison

Generate the overlay alone with `python3 -IB prepare.py "$WK" "$OUT"`.
Append `-ivfsoverlay "$OUT/overlay.json"` to the original standalone
AV1UtilitiesCocoa.mm command with fresh object and dependency paths.
Check both preflights in disassembly and replace only that object at
the original link position. Keep all feature flags unchanged. The guard
adds direct dlopen and dlclose calls in the standalone object. It
does not change other VideoToolbox callers or address an earlier required
load elsewhere. Full WebCore compilation and signed guest execution are
outside the host test.
