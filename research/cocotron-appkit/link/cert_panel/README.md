# Read-only certificate viewer for WebKitLegacy

Opt-in CPU experiment for
[WebInspectorClient.mm lines 348–366](https://github.com/darlinghq/darling-webkit/blob/30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1/Source/WebKitLegacy/mac/WebCoreSupport/WebInspectorClient.mm#L348-L366).
The inspector allocates a panel, supplies its window or the key window,
passes nil delegate and null selector/context with showGroup enabled,
then asks the returned view to show trust and details with editing off.
The parent owns the viewer after Legacy releases the panel.

This subset presents **inside the inspector content view**. There is no
native sheet, modality, delegate callback, approval button, keychain write
or trust override. Cocotron 28b9a60d NSWindow.m:6354 orders a sheet through
CGWindow.m:104–112, whose abstract ordering methods TirolWindow inherits.
The caller must provide an unoccupied window at least 160 by 120 points.
A second viewer in the same content view is refused. Close removes the
viewer. No claim of support for general SecurityInterface clients.

The [pinned Darling headers](https://github.com/darlinghq/darling/tree/2e20fd3dfb6c93ffa52a38288c779be77bd256a0/src/frameworks/SecurityInterface)
provide the class layouts and signatures. The implementation here is
original. Darling's panel starts editable, evaluates trust and has a save
path. In Security c5a91d15 OSX/sec/Security/SecTrust.c:315–329,
SecTrustCopyInputCertificates copies the original inputs. The result and
chain getters at 804 and 1945 can trigger evaluation. Display only supplied
certificates in input order, including subject, issuer, serial and dates.
Trust status is explicitly unavailable. Neither the chain nor the site's
identity is verified here. Names escape controls, backslashes and non-ASCII
UTF-16 units. Names beyond 512 units and serials beyond 64 bytes are marked
as truncated. No certificate data is logged.

## Replay

Run with unwrapped LLVM 21.1.8, Python 3, configured Darling 2e20fd3d
headers, the strict ARM64 SDK and an absent OUT. CA_DIR defaults in this
example to Debian's public CA source directory. The test embeds only the
two hash-checked public Amazon Root CA 1 and 2 DER inputs in scratch.
These unrelated certificates exercise group display without establishing
a valid chain. No store is updated. Keep generated files local.

```sh
CA_DIR=/usr/share/ca-certificates/mozilla
python3 -IB research/cocotron-appkit/link/cert_panel/build.py "$DARLING" "$SDK" "$CA_DIR" "$OUT"
```

Use AppKit, Security, Foundation, CoreFoundation, libobjc.A and libSystem.B
at their existing install paths, including AppKit reexports. The viewer
needs NSPanel, NSVisualEffectView, NSScrollView, NSTextView and NSButton.
The checker enforces the eight read-only Security imports and the four
Objective-C class and metaclass exports. The separate probe additionally
uses certificate, policy and trust creation. The omission link must miss
only the SFCertificatePanel class.

For Legacy comparison add OUT/SecurityInterface directly to the strict
link, keeping other objects fixed. Check the class ordinal points to
/System/Library/Frameworks/SecurityInterface.framework/Versions/A/SecurityInterface.
Exclude any competing provider. For the standalone test substitute
OUT/client as the first-window executable, map the new dylib at a free
slide on each layout, retain the signed SDK closure and enable signature
verification. Expect one `certificate viewer passed` marker and exit 37.
Other check failures return 40 plus client.m line number. Inspect the
captured frame for readable details and Close. Exit alone cannot verify
pixels, input routing or native sheet behavior.

Local strict links reproduced provider 06b961c0 and probe c25b5363 using
diagnostic AppKit and Security 2d3c7c45. The linker warned that libdyld
targets 26.4. These are host checks only. The original SDK, both guest
layouts and actual Legacy interaction remain unverified.
