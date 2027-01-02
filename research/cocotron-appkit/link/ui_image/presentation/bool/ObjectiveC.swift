// SPDX-License-Identifier: Apache-2.0
// Darwin arm64 BOOL uses C _Bool. This overlay is specific to that ABI.
#if !arch(arm64) || !os(macOS)
#error("This Objective-C Boolean bridge targets arm64 macOS")
#endif

@frozen public struct ObjCBool: Sendable, ExpressibleByBooleanLiteral {
    public var boolValue: Bool
    @inlinable public init(_ value: Bool) { boolValue = value }
    @inlinable public init(booleanLiteral value: Bool) { self.init(value) }
}

@inlinable public func _convertBoolToObjCBool(_ value: Bool) -> ObjCBool {
    ObjCBool(value)
}

@inlinable public func _convertObjCBoolToBool(_ value: ObjCBool) -> Bool {
    value.boolValue
}
