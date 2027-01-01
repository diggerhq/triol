# AppIntents default foreground policy

Ghostty 1.4.0 ARM64 has a GetTerminalDetailsIntent witness at 0x1000271e4
that branches to the default AppIntent.openAppWhenRun stub at 0x1008ec094.
The indirect symbol and GOT entry at 0x100f7b350 identify the getter. These
are static observations from LLVM on the slice pinned in integration/ghostty.
They do not establish a call during startup.

The getter returns false for the default policy. An overriding intent supplies
its own witness. This standalone implementation uses Swift's one-bit Boolean
payload and an explicit ABI name so it needs no SDK or Swift standard library.
It exports one of 165 required AppIntents names. The separate protocol
requirement descriptor ending in SbvgZTq, all other metadata, dispatch and
intent execution remain unsupported. No native comparison has been performed.

From this directory run `./build.sh /tmp/intents` for the signed ARM64
image or `./check.sh` for both C05 layouts. Use Swift 6.4.2, Clang, LLVM,
ld64.lld and the runtime/start test prerequisites. The test checks the exact
export, rejects a missing provider and calls through an independently compiled
Swift declaration from a synthetic client. The two pointers are opaque inputs,
not real protocol metadata. A true result exits 9 instead of 37.

## Experimental projected value

Use `./build.sh OUT --swift-core` to include IntentParameter.projectedValue.
This version imports swift_retain from /usr/lib/swift/libswiftCore.dylib.
The linker declaration supplies no code. The default build stays standalone.

The public declaration returns IntentParameter<Value>. Returning the same
instance is a compatibility assumption pending a native identity check.
Ghostty's six calls through stub 0x1008ec1c0 pass self in x20. For example,
0x100028b88 copies x1 to x20, and 0x10002a904 stores the returned x0.
Swift 6.4.2 targeting ARM64 macOS 14 with library evolution emits the same
symbol and a tail call to swift_retain for an original final generic class
with a computed property returning self. The result owns one reference.

The guest test gives x0 a distinct decoy and checks two objects, repeated
projection and balanced counts. Only the test uses a counter in place of
Swift core. A missing Swift core must stop loading. These checks do not
establish native identity, Swift object allocation or Ghostty startup.
