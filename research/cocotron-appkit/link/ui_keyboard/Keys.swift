// SPDX-License-Identifier: Apache-2.0
@frozen public struct EventModifiers: OptionSet, Sendable {
    public let rawValue: Int
    public init(rawValue: Int) { self.rawValue = rawValue }
    public static let capsLock = Self(rawValue: 1 << 16)
    public static let shift = Self(rawValue: 1 << 17)
    public static let control = Self(rawValue: 1 << 18)
    public static let option = Self(rawValue: 1 << 19)
    public static let command = Self(rawValue: 1 << 20)
}

public struct KeyEquivalent: Equatable, Sendable {
    public let character: Character
    public init(_ character: Character) { self.character = character }
    public static var tab: Self { Self("\t") }
    public static var space: Self { Self(" ") }
    public static var delete: Self { Self("\u{7f}") }
    public static var escape: Self { Self("\u{1b}") }
    public static var `return`: Self { Self("\r") }
    public static var upArrow: Self { Self("\u{f700}") }
    public static var downArrow: Self { Self("\u{f701}") }
    public static var leftArrow: Self { Self("\u{f702}") }
    public static var rightArrow: Self { Self("\u{f703}") }
    public static var deleteForward: Self { Self("\u{f728}") }
    public static var home: Self { Self("\u{f729}") }
    public static var end: Self { Self("\u{f72b}") }
    public static var pageUp: Self { Self("\u{f72c}") }
    public static var pageDown: Self { Self("\u{f72d}") }
}

public struct KeyboardShortcut: Equatable, Sendable {
    public let key: KeyEquivalent
    public let modifiers: EventModifiers
    public init(_ key: KeyEquivalent, modifiers: EventModifiers = .command) {
        self.key = key
        self.modifiers = modifiers
    }
    public static var cancelAction: Self { Self(.escape, modifiers: []) }
    public static var defaultAction: Self { Self(.return, modifiers: []) }
}

// Do not retain or invoke the old action after cancellation or reentrant release.
final class KeyTracking {
    private var pending: (KeyboardShortcut, (Bool) -> Void)?
    func press(_ input: KeyboardShortcut, matching shortcut: KeyboardShortcut,
               completion: @escaping (Bool) -> Void) -> Bool {
        guard pending == nil, input == shortcut else { return false }
        pending = (input, completion)
        return true
    }

    func release(_ input: KeyboardShortcut) -> Bool {
        guard let (expected, completion) = pending else { return false }
        pending = nil
        completion(input == expected)
        return input == expected
    }

    var isTracking: Bool { pending != nil }

    func cancel() {
        let old = pending
        pending = nil
        old?.1(false)
    }
}
