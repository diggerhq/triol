// SPDX-License-Identifier: Apache-2.0
@_exported import ObjCABI

@frozen public struct Selector: Equatable {
    @usableFromInline internal let pointer: UnsafeRawPointer
    public init(_ name: String) {
        pointer = name.withCString { registerSelector($0) }
    }
    public static func == (a: Selector, b: Selector) -> Bool { a.pointer == b.pointer }
}

extension NSObject: @retroactive Hashable {
    public static func == (a: NSObject, b: NSObject) -> Bool { a.isEqual(b) }
    public var hashValue: Int { Int(bitPattern: hash) }
    public func hash(into hasher: inout Hasher) { hasher.combine(hash) }
    public func _rawHashValue(seed: Int) -> Int { hash._rawHashValue(seed: seed) }
}
