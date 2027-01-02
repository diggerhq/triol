// SPDX-License-Identifier: Apache-2.0

public protocol _CFObject: AnyObject, Hashable {}

extension _CFObject {
    public static func == (lhs: Self, rhs: Self) -> Bool { CFEqual(lhs, rhs) != 0 }
    public var hashValue: Int { Int(bitPattern: CFHash(self)) }
    public func hash(into hasher: inout Hasher) { hasher.combine(hashValue) }
}
