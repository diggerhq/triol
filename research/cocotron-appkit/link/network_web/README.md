# Network for DNSResolveQueueCFNet and ResourceError

Original Apache-2.0 implementation. Interface and ownership references
only, from [Darling WebKit 30ac25c3](https://github.com/darlinghq/darling-webkit/tree/30ac25c3/Source):
WebCore/platform/network/cf/DNSResolveQueueCFNet.cpp, PAL's CFNetworkSPI.h
and NetworkSPI.h, and WTF's NetworkOSObject.h and TypeCastsOSObject.h.
The 22 names in exports.txt cover both source-application variants and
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
No fallback DNS server or WebCore feature changes.

## Tracker metadata on direct paths

Pinned WebCore/platform/network/mac/ResourceErrorMac.mm:319–353 checks
_NSURLErrorBlockedTrackerFailureKey separately. It gets the path from
_NSURLErrorNWPathKey on the error or an underlying error, copies its
effective endpoint (+1) and borrows the tracker name. A path snapshots
its direct destination and copies only a nonempty name supplied by the
session's lookup callback. An unclassified destination has no name.
The original host is never substituted for a missing verdict. There is
no proxy routing in this provider.

Pinned WebKit/Platform/cocoa/WebPrivacyHelpers.mm:700–739 supplies that
callback via nw_context_set_tracker_lookup_callback. Configure the context
before path creation, without concurrent mutation. The callback runs
synchronously and can inspect type, hostname or address. The provider
reports metadata only. It neither interprets canBlock as a blocking
decision nor changes the request's privacy policy. ABI references include
Darling libnetwork 4526b4c2 nw/endpoint.h and nw/path.h.

Integration still needs the optional libnetwork lookup to reach the
setter exported here, WebPrivacy data, and CFNetwork to attach this
provider's path to an actual blocked error. A successful direct link
does not demonstrate those dependencies. The host test installs its own
lookup and checks a distinct canonical name, miss, removal, invalid path,
and lifetimes after releasing the context and path. No network request
is made by the tracker test.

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
