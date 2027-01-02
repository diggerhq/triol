# Five WebKitLegacy Carbon calls

These are optional source overlays for [Darling 2e20fd3d](https://github.com/darlinghq/darling/tree/2e20fd3dfb6c93ffa52a38288c779be77bd256a0/src/frameworks).
Keep upstream sources, derived files and objects in scratch. The original
licenses and notices apply there, including GPL-3.0-or-later on TextServices
and the CarbonCore units. The scripts check four source hashes before writing.

## Behavior

The callers are in [WebKitLegacy 30ac25c3](https://github.com/darlinghq/darling-webkit/tree/30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1/Source/WebKitLegacy).

* mac/WebView/WebHTMLView.mm lines 6757–6770 deliberately pass a null
  document for password fields. Reuse TextInputSources.c unchanged. Its
  filter returns a retained list of the backend's current keyboard if it
  advertises ASCII support, or an empty list when no layout is available.
  Darling marks its current keyboard enabled and ASCII capable. No new
  layout or IME is provided here.
* TextServices.c rejects every null document. Handle only the null
  document's enabled input sources tag (`enis`). Store a process-wide
  array snapshot under the TSM mutex, independent of the active document.
  The getter returns a borrowed reference until replacement or removal,
  for serialized UI use. Other tags and real documents follow Darling.
  WebKit still owns the EnableSecureEventInput and DisableSecureEventInput
  transitions. Storing this property does not establish that the event
  backend enforces secure input or keyboard selection.
* mac/WebView/WebView.mm lines 7444–7449 convert JS milliseconds to CF
  seconds and use the descriptor only on success. Return signed local
  seconds since 1904 per Darling DateTimeUtils.h. Round down to the
  containing second, using localtime_r at that instant. Fail with paramErr
  without writing output on range, pointer or calendar conversion errors.
  The reverse conversion is outside this change.
* WebCoreSupport/SocketStreamHandleImplCFNet.cpp lines 660–675 use a
  nonempty comment for OSStatus errors. Supply static English descriptions
  for a bounded set including TLS failures. Other codes return an empty
  string for WebKit's CFErrorCopyDescription fallback.

## Reproduce

Run here with absolute paths, fresh output directories and LLVM 21.
Set SWIFT to the Linux Swift lib/swift directory. ZIGINC is the Zig
lib/libc/include/any-darwin-any directory for the ARM64 excerpt check.

```sh
./check.sh "$SRC/darling/src/frameworks" "$host"
./cross.sh "$host"
```

The host compiles pinned TSM code with Linux CoreFoundation. The filter
accepts a supplied current-layout dictionary for this test only. The date
and comment tests use the generated function bodies. The ARM64 probe
imports exactly exports.txt. Without providers the strict link must miss
exactly those five. With ZIGINC set, compiling the unmodified filter and
overlaid excerpts must leave exactly the object's own platform imports.
These checks do not produce a runnable SDK image.

## SDK replay

Use the existing AppKit scratch source root containing darling and objc4.

```sh
python3 -IB sdk.py "$SRC" "$out"
grep -E '^_(TIS|TSM)' exports.txt > "$out/hi.add"
grep -E '^_(GetMac|UCConvert)' exports.txt > "$out/cc.add"
```

Replay the saved strict HIToolbox and CarbonCore link commands into fresh
outputs. Union each existing export list with its corresponding .add file
using LC_ALL=C sort -u. Keep TextInputSources.c.o and add or replace
TextServices.c.o in HIToolbox. Replace DateTimeUtils.cpp.o and add or
replace Debugging.cpp.o in CarbonCore. Use each input once. Preserve the
existing install names and dependency order. Check the generated .imports
files and reject any new unresolved dependencies. Then use the resulting
images and the same strict libSystem. Pass the SDK root before the three
images so ld64.lld can resolve libSystem's reexports. An exported SDK
variable also works. The explicit root takes precedence. Neither root is
used by the isolated omission or excerpt checks.

```sh
./cross.sh "$out" -syslibroot "$SDK" "$HIToolbox" "$CarbonCore" \
    "$SDK/usr/lib/libSystem.B.dylib"
```

The last invocation also strictly links the probe. Its expected guest exit
is 37 in UTC. Replay the original Legacy link with just those framework
changes, comparing sorted undefined sets. Require exactly the five removals
and no additions or other errors. Full SDK and guest replay are separate
from the Linux and object checks.
