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
