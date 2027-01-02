# Network for DNSResolveQueueCFNet

Original Apache-2.0 implementation. Interface and ownership references
only, from [Darling WebKit 30ac25c3](https://github.com/darlinghq/darling-webkit/tree/30ac25c3/Source):
WebCore/platform/network/cf/DNSResolveQueueCFNet.cpp, PAL's CFNetworkSPI.h
and NetworkSPI.h, and WTF's NetworkOSObject.h and TypeCastsOSObject.h.
The 17 names in exports.txt cover both source-application variants and
nw_retain/release. This is the provider/test inventory, not a measurement
of the final WebCore object.

A host endpoint and parameter snapshot supply one system getaddrinfo
lookup on a global dispatch queue. A single terminal update (status 2)
on the supplied queue borrows the result array, or gets null on error.
The endpoint protocol is required for WebCore's runtime cast. Cancellation
drops the callback if delivery hasn't claimed it. It cannot interrupt
an in-flight libc lookup. No continuous monitoring or handler replacement.

Source attribution is stored on the path, not used to impersonate another
process or implement per-app routing. No request logging at any level.
No tracker classification, advanced privacy exports, fallback DNS server
or WebCore feature changes. Keep the existing privacy checks and their
unresolved imports visible to the linker.

## Reproduce

On Debian trixie with clang, gcc, libgnustep-base-dev, libblocksruntime-dev
and swiftlang, run from this directory:

```sh
./check.sh
ASAN_OPTIONS=detect_leaks=0 CFLAGS=-fsanitize=address,undefined ./check.sh
```

With LLVM including llvm-nm and ld64.lld, configured Darling headers and
the strict L04 SDK containing Foundation, libobjc and libSystem:

```sh
headers="$DARLING/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
./cross.sh "$headers" "$SDK" "$OUT"
```

Use absolute paths. Pass - for SDK to stop after comparing ARM64
definitions and client imports. Full mode produces $OUT/Network with
install name /System/Library/Frameworks/Network.framework/Versions/A/Network
and links $OUT/client. Pass the provider directly to the WebCore link.
The strict SDK must actually supply getaddrinfo/freeaddrinfo, dispatch
and Blocks. A missing dependency is a blocker.

Host checks passed with Clang 19, GNUstep and Swift 6 libdispatch, including
ASan/UBSan (leak detection off). Cases include localhost, numeric v4/v6,
bad name, invalid privacy level, retained addresses after completion,
callback queue, self-cancel and cancellation on a suspended queue.
ARM64 object comparison passed using the Darwin libc headers distributed
with Zig 0.14.0-dev.2456. No strict SDK, guest run, external DNS or full
WebCore link verified here.
