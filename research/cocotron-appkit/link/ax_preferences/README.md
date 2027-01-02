# WebCore zoom and text legibility

Opt-in, process-local experiment. Link `preferences.o` into the image
whose embedder calls the two hidden hooks. Only the four names in
`exports.txt` are public. The standalone dylib is a linkage control.
Without an embedder there is no zoom renderer or preference source.

## Demand and ABI

Inspected [Darling WebKit 30ac25c3](https://github.com/darlinghq/darling-webkit/tree/30ac25c3/Source)
and its 1,038 WebCore and 75 PAL release objects with LLVM 21.1.8.
Only two objects import these names.

- `editing/mac/FrameSelectionMac.mm:85` sends caret changes through
  ChromeClient. WebKitLegacy's WebChromeClient.mm:1164 forwards directly.
  WebKit's WebChromeClient.cpp:2116 sends IPC to WebPageProxyMac.mm:903.
  In `UniversalAccessZoom.mm.o`, WebCore::changeUniversalAccessZoomFocus
  branches on UAZoomEnabled at 0x18. It converts both rectangles to
  primary-screen user space and passes their addresses in x0 and x1
  and insertion point 1 in w2 at 0x8c. WebCore ignores the result.
- `UnifiedSource-3c72abbe-50.cpp.o` includes
  `platform/graphics/cocoa/FontCacheCoreText.cpp`. The cached Boolean at
  line 129 is initialized from preparePlatformFont (0x38cc) and refreshed
  in FontCache::platformInvalidate (0x4b38, 0x4b88). FontCache::platformInit
  at line 187 registers the local observer. The GOT load at 0x3cd4 is
  followed by a pointer load into x3 at 0x3cdc and CFNotificationCenterAddObserver
  at 0x3cf0. Its callback schedules invalidation of all font caches.

Use PAL/pal/spi/cocoa/AccessibilitySupportSPI.h:55–56 for CFStringRef data
and the Boolean getter. The [Darling 2e20fd3d](https://github.com/darlinghq/darling/tree/2e20fd3d/src)
libaccessibility getter stub declares a conflicting void pointer.
AccessibilityNotifications.c:26 records the string value from observations
of macOS 26.7.3 and 10.14.4. A CFSTR object backs the exported pointer.
HIServices/UniversalAccess.h supplies the zoom signatures, including
UInt32 focus type and signed OSStatus. No external implementation copied.
Original code is Apache-2.0. Darling headers are build inputs only.

## Behavior

Call the private hooks and zoom functions on the main thread.
`tirolConfigureZoom(scale, render)` installs a synchronous renderer for
a scale above one. Pass NULL to detach. The callback receives the
magnified source viewport and original focus type. The viewport centers
on the optional highlight or the view, clipped to the view. Zero-width
carets are valid. Invalid input returns paramErr (-50), no renderer
returns unimpErr (-4), and renderer errors propagate unchanged.
The embedder owns pixel rendering. No compositor is installed here.

`tirolSetTextLegibility` publishes an atomic Boolean before posting a
local CF notification on each transition. Reads are safe from other
threads. Initial state is off. No system preference persistence, remote
notifications, font changes or accessibility service is claimed.

## Reproduce

Use unwrapped LLVM 21.1.8, GCC and a populated Darling header SDK.
Choose a fresh output directory. Run from this directory.

```sh
headers="$DARLING/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
./check.sh "$headers" "$OUT"
```

The Linux test uses a recording CF boundary. It checks transition order,
duplicate suppression, focus geometry, disabled and invalid requests,
and failed rendering. The cross check compiles the real observer path,
checks both CFString relocations, strictly links an observer with the
private hooks and a separate four-import client, and verifies omission.
The default test-only TBD supplies CF interface names. Pass a real ARM64
CoreFoundation image as argument three to replace it. Never stage the
test TBD. The ARM64 programs have not been executed in a guest.

For the original SDK owner, add only `$OUT/preferences.o` to the existing
strict comparison with real CoreFoundation. Verify changes against the
actual before set. This directory does not rerun the full WebCore link.

To reproduce the caller inventory from the fallback build directory
with AX pointing to this directory, run

```sh
xargs -d '\n' llvm-nm -A -u <objects.txt | awk 'NR==FNR { names[$1]=1; next } $NF in names' "$AX/exports.txt" -
```
