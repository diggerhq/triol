// SPDX-License-Identifier: Apache-2.0
// Resilient SwiftUI values, independent of the view graph.
public enum ColorScheme: Hashable, CaseIterable { case light, dark }
public enum ControlSize: Hashable, CaseIterable { case mini, small, regular, large, extraLarge }
public enum DropOperation: Hashable { case cancel, forbidden, copy, move }

public struct DropProposal {
    public let operation: DropOperation
    public init(operation: DropOperation) { self.operation = operation }
}

public enum TextAlignment: Hashable, CaseIterable { case leading, center, trailing }
public enum MoveCommandDirection: Hashable { case up, down, left, right }
public enum AccessibilityAdjustmentDirection: Hashable { case increment, decrement }
public enum RoundedCornerStyle: Hashable {
    case circular, continuous

    public static func == (lhs: Self, rhs: Self) -> Bool {
        switch (lhs, rhs) {
        case (.circular, .circular), (.continuous, .continuous): return true
        default: return false
        }
    }
}

public enum CoordinateSpace: Hashable {
    case global, local, named(AnyHashable)
}

public enum BlendMode: Hashable {
    case normal, multiply, screen, overlay, darken, lighten, colorDodge, colorBurn
    case softLight, hardLight, difference, exclusion, hue, saturation, color, luminosity
    case sourceAtop, destinationOver, destinationOut, plusDarker, plusLighter
}

public struct SubmitTriggers: OptionSet, Sendable {
    public let rawValue: UInt
    public init(rawValue: UInt) { self.rawValue = rawValue }
    public static let text = Self(rawValue: 1)
    public static let search = Self(rawValue: 2)
}
