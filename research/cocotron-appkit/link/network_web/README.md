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

## Optional TCP loopback and WebKit imports

The default build keeps the DNS inventory above. Use the extended profile
for the nine Network imports referenced by the pinned WebKit build.

```sh
export TIROL_NETWORK_CONNECTIONS=1
./check.sh
ASAN_OPTIONS=detect_leaks=0 CFLAGS=-fsanitize=address,undefined ./check.sh
./cross.sh "$headers" - "$OUT"
./cross.sh "$headers" "$SDK" "$OUT"
```

For a separate SDK build compile network.m with
`-DTIROL_NETWORK_CONNECTIONS` and combine exports.txt and connection.exports
with `LC_ALL=C sort`. The twelve additional exports comprise the nine in
nine.m plus a connection constructor, port accessor and producer bridge.
The socket, pthread, Blocks, dispatch and Objective-C imports are recorded
in platform.api by the omission check. A real SDK build must supply them.

### Scope and provenance

* NetworkDataTaskCocoa.mm:301 and PAL NetworkSPI.h use a host-order
  numeric port, including zero. NetworkSessionCocoa.mm:870 copies a
  recorded proxy endpoint. A metrics producer can use
  `tirol_nw_establishment_report_create` with the actual proxy or nil for
  a direct route. The report retains that endpoint. This does not add a
  proxy transport or attach reports to CFNetwork metrics.
* NetworkTransportStreamCocoa.mm:55–111,203,242 and
  NetworkTransportSessionCocoa.mm:256,412,526 use callbacks on a serial
  queue and obtain connections from WebTransport groups. Darling
  libnetwork 4526b4c2 has its own connection classes, protocol stack and
  TLS dependencies. Those objects cannot be treated as Tirol objects.
  The new implementation uses its own handles. Invalid connection or
  report addresses are checked against live objects before access.
  A foreign send or receive fails synchronously without a callback queue.
* Only explicit 127.0.0.1 and ::1 TCP connections with a nonzero port
  and default privacy are admitted. No DNS fallback, proxy rerouting,
  UDP, TLS, QUIC, WebTransport or imported connection adoption. The
  caller must own the inputs, set a serial queue and handler before
  start, and submit data after ready. Each direction uses its own FIFO
  queue. Default message completion does not send a TCP FIN. Receive
  reports stream EOF and accepts minimum lengths through 1 MiB. Cancel
  shuts down pending socket I/O. The system connect call can finish in
  the background. State and completion errors are opaque objects.

### Checks

The extended host client runs the original privacy, resolver and
cancellation controls alongside IPv4 and IPv6 socket exchanges. It tests
refusal, rejection of protected and non-loopback routes, callback queue,
invalid receive sizes, wrong contexts, EOF, cancellation, report ownership
and foreign handles with unreadable addresses. It does not require an
external server. GNUstep and Clang 19 passed normally and with ASan/UBSan
(leak detection disabled).

The ARM64 consumer references exactly nine symbols. Each individual
omission must fail its strict link on that name alone. Three additional
link probes require the QUIC and WebTransport group entry points to be
absent. LLVM 21.1.8 passed these checks in SDK-free mode. In that mode
only, the temporary producer allows unresolved platform symbols via
`-U`. It is unsuitable for execution. With an SDK, both the provider
and each omission build require strict platform resolution. The ABI
probe alone does not verify a full WebKit link or guest socket behavior.
