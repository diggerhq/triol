// SPDX-License-Identifier: Apache-2.0
// Model the two words of Swift Character without importing an SDK. The
// BridgeObject field makes Swift emit ARC and single-payload enum witnesses.

precedencegroup AssignmentPrecedence { assignment: true }
@frozen public struct EventModifiers {
    @usableFromInline internal let bits: Builtin.Int64
    @_silgen_name("$s7SwiftUI14EventModifiersV8rawValueACSi_tcfC")
    public init(rawValue: Builtin.Int64) { bits = rawValue }
}

public struct KeyEquivalent {
    private let first: Builtin.Int64
    private let second: Builtin.BridgeObject

    @_silgen_name("$s7SwiftUI13KeyEquivalentVyACSJcfC")
    public init(_ value: (Builtin.Int64, Builtin.BridgeObject)) {
        (first, second) = value
    }

    @_silgen_name("$s7SwiftUI13KeyEquivalentV9characterSJvg")
    public func character() -> (Builtin.Int64, Builtin.BridgeObject) {
        return (first, second)
    }
}

public struct KeyboardShortcut {
    public let key: KeyEquivalent
    public let modifiers: EventModifiers

    public init(_ key: KeyEquivalent, modifiers: EventModifiers) {
        self.key = key
        self.modifiers = modifiers
    }
}
