# Swift AppKit forwarding for Ghostty

Ghostty 1.4.0 imports exactly two required Swift functions from
`/usr/lib/swift/libswiftAppKit.dylib` at ordinal 46. The separate AppKit
framework at ordinal 8 still has its own dependencies. **Keep all these
diagnostic images out of the guest store.** The overlay links strictly.
The underlying AppKit and UIFoundation builds still require dynamic lookup.

Build the [diagnostic framework pair](../README.md) first. From
`research/cocotron-appkit`, reuse its output and the verified Ghostty
archive cache. Give the overlay a fresh scratch directory outside the tree.

```sh
python3 -IB link/overlay/check.py "$scratch/work" "$scratch/overlay" --arm64
```

Alternatively append `--thin /path/to/ghostty-arm64` for a previously
extracted slice. Both paths check the same binary hash. The reference run
used Linux Swift 6.4.2, LLVM 21.1.8 and QEMU user mode 11.1.2. Omit
`--arm64` to skip the execution test. Two scratch builds produced identical
overlay SHA-256 `7267d6a15cdb5999f4b9a42d0464e86b3f062893d78381027891114f796dc548`.

## ABI and scope

The call sites match [Ghostty v1.4.0](https://github.com/ghostty-org/ghostty/tree/83fb95624b0439ee660c2679b43b38c8b63769cd/macos/Sources/App).
In the main routine starting at `0x100002544`, after initialization and command-line handling,
`main.swift:33` passes argc in w0 and argv in x1. The Swift entry forwards
them to Cocotron's C `NSApplicationMain` and returns its Int32 result.
At `0x10000c210`, `AppDelegate.swift:709–712` invokes the static
`NSSound.beep()` extension for a configured system bell. The metatype in
x20 is unused and preserved across the call to `NSBeep`. The pinned
Cocotron implementations are in `AppKit/NSApplication.m:3992` and
`AppKit/NSGraphics.m:934`.

The compiler uses explicit Swift ABI entry names and C calling conventions
without an Apple SDK. The check compares the entire export set with the
pinned client's imports, requires both strong bindings to the real AppKit
install name, and checks that omitting AppKit fails on both C functions.

The optional Linux ARM64 test embeds the linked Mach-O code page unchanged
and supplies two recording addresses at its GOT offsets. It checks both
calls in order, argc, pointer identity, a negative return value and x20
preservation. Swapping the two addresses must fail with status 71.
This exercises the forwarding instructions only. The test does not run
the Darwin loader, Ghostty, AppKit's event loop or the audio backend.
