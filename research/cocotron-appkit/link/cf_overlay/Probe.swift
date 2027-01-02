// SPDX-License-Identifier: Apache-2.0
import CoreFoundation
import CoreGraphics


public struct Sample {
    public let scalar: CGFloat
}

@inline(never)
public func matches<T: _CFObject>(_ a: T, _ b: T) -> Bool {
    a == b && a.hashValue == b.hashValue
}

@_cdecl("checkCF")
public func checkCF(_ a: CFData, _ b: CFData, _ c: CFData, _ expected: UInt) -> Int32 {
    guard a !== b, a == b, a != c, matches(a, b), !matches(a, c),
          a.hashValue == Int(bitPattern: expected) else { return 1 }
    var ha = Hasher(), hb = ha
    a.hash(into: &ha)
    b.hash(into: &hb)
    guard ha.finalize() == hb.finalize() else { return 2 }
    let value: any Codable = CGFloat(4.25)
    guard (value as? CGFloat)?.native == 4.25 else { return 3 }
    return 37
}
