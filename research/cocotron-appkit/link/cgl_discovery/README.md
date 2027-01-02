# CPU display discovery

Build from the repository root with LLVM 21.1.8, the configured pinned
Cocotron source tree, a strict SDK with its AppKit reexports, and a new OUT.

```sh
python3 -IB research/cocotron-appkit/link/cgl_discovery/build.py "$SRC" "$SDK" "$OUT"
```

In the existing signed first-window s1 and s2 manifests replace only
/bin/c05prog with OUT/cg, then OUT/screen, regenerating each launch with
the lookup interpreter, --aliases --verify-signatures --large-store.
Keep the CPU providers and slides fixed. Leave OpenGL absent. Capture serial
output and exit status separately. Both binaries linked locally against
pinned CoreGraphics and diagnostic dependencies. Guest execution requires
the original SDK closure.

* 37 means all checks for that variant passed. Both require one active,
  online and main display (ID 1), mask 1, inverse mapping, invalid input
  controls and a working CoreGraphics handle lookup before the OpenGL miss.
* 40 indicates output failure, 41–45 display failures, 46–48 loader control
  failures, 49 a GL close failure, 50 all three GL symbols present and
  51 a partial provider. A lookup says nothing about working GL hardware.
* Only screen reads NSScreenNumber. 52–55 distinguish count, missing key,
  zero ID and inconsistent mapping. Check tirol_display.m's screen creation
  against NSDisplay.m's cgDirectDisplayID assignment if it returns 54.

At darling-webkit 30ac25c3, PlatformMac.cmake and SourcesCocoa.txt list
PlatformScreenMac.mm. Its collectScreenProperties reads NSScreenNumber and
uses a nonzero mask to reach gpuIDForDisplayMask. Inspect the retained
object with llvm-objdump -drC for the mask call, conditional branch and
OpenGL soft-link calls in those functions. Source inclusion and this
standalone probe cannot establish execution in WebCore.

OpenGLSoftLinkCocoa.h uses WTF/cocoa/SoftLinking.h. Check
PAL::isOpenGLFrameworkAvailable() before the first required wrapper.
The optional load uses OpenGLLibrary(true). On C05 only mapped paths
are available. For partial providers also resolve CGLQueryRendererInfo,
CGLDescribeRenderer and CGLDestroyRendererInfo on the handle before use.
Return the existing unknown GPU ID (0) when unavailable and retain the
renderer query on supported systems. This test changes no feature flags.
