# runtime/swift — L15 Swift runtime for arm64-apple-macosx

Builds libswiftCore and libswiftSwiftOnoneSupport (`/usr/lib/swift/*.dylib`) from
swiftlang/swift `swift-6.4.4-RELEASE`, with Objective-C interop, cross-compiled on
Linux with the swift.org toolchain. There is no Apple SDK: the sysroot is assembled
from pinned apple-oss-distributions headers (`tools/mksysroot.sh`), and link-time
system libraries are TBD stubs (`tests/stubs/tbd`). Nothing upstream is vendored.
L16 owns Concurrency and the overlays.

Work in progress: see the draft PR (L15) for status and stubs.
