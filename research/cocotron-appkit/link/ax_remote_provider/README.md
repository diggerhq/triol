# Remote accessibility provider experiment

Source only. No SDK exports or changes to the AppKit baseline. Use only in
a separate test build until the ordinary and remote controls of #792 pass
live role, title, owner and death checks on both guest layouts.

## Build

From research/cocotron-appkit with unwrapped LLVM 21.1.8 on PATH, in
fresh scratch outside the checkout (or reuse an already fetched pinned src):

```sh
scratch=$(mktemp -d)
sh tools/fetch.sh "$scratch/src"
python3 -IB link/ax_remote_provider/compile.py "$scratch/src" "$scratch/objects"
```

For the SDK team's isolated strict replay:

* Add RemoteAX.c.o **inside HIServices** alongside AXCodec, AXUIElement,
  AXTransport and AXRequests. The codec symbols are hidden. Allow
  _TirolAXCopyRemoteToken and _TirolAXCreateRemoteElement across the
  framework boundary in this test build only. AppKit and #792 also need
  _AXUIElementGetPid, _AXUIElementCopyAttributeValue and the existing
  AX server and application controls. Keep both *_test.*.o probes out of the provider images.
* Add RemoteElement.m.o **inside AppKit** with NSAccessibilityServer.m.o.
  Omit Cocotron's placeholder NSAccessibilityRemoteUIElement.m.o. Use
  the pinned private AppKit header and manual reference counting.
* LaunchServices needs _LSCheckInAccessibilityPort and _LSCopyAccessibilityPort
  (C names, with one additional underscore in Mach-O), a running lsd
  check-in and lookup route, and delivery of a live port and PID version.
  AXServerStart needs task_info(TASK_AUDIT_TOKEN), a receive right, a
  receiver pthread and main CFRunLoop. AXTransport requires bounded
  cross-task Mach messages, send-once replies and audit trailers with
  matching PID and version. Neither a local request nor a link proves this.
* Rebuild and sign outside the shipping SDK. Run the original #792 probe
  with its child server. Never use diagnostic dynamic lookup to satisfy
  missing dependencies.

## Identity and lifetime

Pinned WebKit 30ac25c3 AccessibilityObjectMac.mm:511–530 copies opaque
bytes. WebViewImpl.mm:3793–3856 imports before registration. WebPageMac.mm
also imports UI tokens without registration. Each import captures
a per-PID lifetime even before registration. The first registration
adopts it. The final balanced unregister detaches it, including proxies
that have never been read. A new registration cannot revive those
proxies. Never-registered proxies share a lifetime until their last
release. An unmatched unregister leaves that lifetime untouched.
The PID remains available for cleanup. Each string attribute read calls
HIServices again, including AXRole, AXRoleDescription and AXTitle. Other
attribute types, child proxies and actions are outside this subset.

Darling Cocotron 28b9a60d NSAccessibilityServer.m:129 creates a local
reference only after AXServerStart. Darling 2e20fd3d AXServerGetToken
checks local PID and process version. The private Tirol envelope carries
a four-byte format marker, little-endian PID and process version followed
by the pinned AXCodec element encoding. It rejects zero identity fields,
application token zero (which loses version), alternate providers, local
imports, wrong types and trailing data. This format is neither a secret
nor authorization, and has no claimed interoperability with Apple tokens.
Treat the decoded identity as untrusted. Before publishing a proxy the
bridge requests a nonempty AXRole. AXTransport.c:747 checks the registered
generation and :650 checks the reply trailer. Stale references must fail
there even if the same PID now has a different owner.

## Evidence

The four ARM64 objects compiled with the pinned open headers. The
standalone codec_test.c ran under Linux Clang 19 ASan and UBSan linked
against pinned AXCodec.c, AXUIElement.c, AXValue.c and AXTextMarker.c,
Swift CoreFoundation and GNUstep geometry types. It checks a real AX
reference round trip, mismatched writer PID and version, wrong type,
truncation, extra bytes, bad marker, local PID and reserved tokens.
It exercises no Mach transport. Live remote attributes, stale imports
and process death remain unverified.

Original Apache-2.0 experiment. External sources and their licenses remain
in the scratch trees pinned by ../../pins.json. No external code or
binaries are included here.

## Registration and live identity controls

The shared registration logic in Registration.h passed registration_test.m
under GNUstep Base. It checks invalidation before first read, nested
registrations, re-registration and release of old proxies while two
never-registered references remain live. Run in scratch with an absolute
path to this directory in PROVIDER:

```sh
clang $(gnustep-config --objc-flags) -I$(gcc -print-file-name=include) \
    "$PROVIDER/registration_test.m" -o registration_test $(gnustep-config --base-libs)
./registration_test
```

In addition to unchanged #792, use the following second probe in a
fresh directory. From the repo root with #792 fetched locally:

```sh
dir=research/cocotron-appkit/link
extra=$(mktemp -d)
for f in probe.m cross.sh; do
    git show "3ca30d99:$dir/ax_remote/$f" > "$extra/$f"
done
patch -d "$extra" -p1 < "$dir/ax_remote_provider/identity.patch"
bash "$extra/cross.sh" "$HEADERS" "$TEST_ROOT" "$extra/build"
```

The extended probe compiled for ARM64. Its live checks require the real
peer to answer an unregistered read. Another proxy must stop answering
after a full register/unregister cycle before its first read. Re-registering
must leave the old proxy invalid and let a fresh import read the live
title. Imports with a changed nonzero generation or zero element ID must
fail. After peer death both title reads and fresh imports must fail, in
addition to the original role and ordinary AX checks. No live run claimed.
