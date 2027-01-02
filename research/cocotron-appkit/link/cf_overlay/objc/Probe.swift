// SPDX-License-Identifier: Apache-2.0
import ObjectiveC

public struct Entry {
    public let selector: Selector
}

@_optimize(none)
private func equal<T: Equatable>(_ a: T, _ b: T) -> Bool { a == b }

@_optimize(none)
private func hashed<T: Hashable>(_ a: T) -> Int { a.hashValue }

@_optimize(none)
private func combined<T: Hashable>(_ value: T) -> Int {
    var hasher = Hasher()
    value.hash(into: &hasher)
    return hasher.finalize()
}

@_cdecl("probe")
public func probe(_ a: NSObject, _ b: NSObject, _ c: NSObject,
                  _ expected: UnsafeRawPointer, _ seed: Int) -> Int32 {
    let spelling = "isEqual:", other = "hash"
    let name = Selector(spelling)
    guard MemoryLayout<Selector>.size == MemoryLayout<UnsafeRawPointer>.size,
          unsafeBitCast(name, to: UnsafeRawPointer.self) == expected,
          name == Selector(spelling), !(name == Selector(other)) else { return 1 }
    guard a !== b, a == b, !(a == c), equal(a, b), !equal(a, c) else { return 2 }
    guard hashed(a) == 73, hashed(b) == 73, hashed(c) == 74 else { return 3 }
    guard a._rawHashValue(seed: seed) == 73._rawHashValue(seed: seed),
          b._rawHashValue(seed: seed) == a._rawHashValue(seed: seed),
          c._rawHashValue(seed: seed) == 74._rawHashValue(seed: seed) else { return 4 }
    guard combined(a) == combined(UInt(73)), combined(c) == combined(UInt(74)) else { return 5 }
    return 37
}
