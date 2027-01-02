// SPDX-License-Identifier: Apache-2.0
import Darwin

@_cdecl("ignoredBits")
public func ignoredBits() -> UInt {
    unsafeBitCast(Darwin.SIG_IGN, to: UInt.self)
}
