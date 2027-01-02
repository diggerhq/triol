// SPDX-License-Identifier: Apache-2.0
// The Darwin C boundary takes an int and the address of the argument vector.
// This overlay neither reads nor retains the vector or its strings.
@_extern(c, "NSApplicationMain")
private func runApplication(_ argc: Builtin.Int32, _ argv: Builtin.RawPointer) -> Builtin.Int32

@_extern(c, "NSBeep")
private func beep()

// NSApplicationMain(Int32, UnsafeMutablePointer<UnsafeMutablePointer<Int8>?>) -> Int32
@_silgen_name("$s6AppKit17NSApplicationMainys5Int32VAD_SpySpys4Int8VGSgGtF")
public func launch(_ argc: Builtin.Int32, _ argv: Builtin.RawPointer) -> Builtin.Int32 {
    return runApplication(argc, argv)
}

// The static NSSound extension needs no state from the metatype in x20.
@_silgen_name("$sSo7NSSoundC6AppKitE4beepyyFZ")
public func soundBell() {
    beep()
}
