// SPDX-License-Identifier: Apache-2.0
import CoreGraphics

// Replace the layout_values assembly leaves as a unit. Guides remain
// one-word, non-owning identities, shared by every getter in this image.
@frozen public struct HorizontalAlignment: Equatable {
    fileprivate let position: Int
    public static var leading: Self { Self(position: 0) }
    public static var center: Self { Self(position: 1) }
    public static var trailing: Self { Self(position: 2) }
}

@frozen public struct VerticalAlignment: Equatable {
    fileprivate let position: Int
    public static var top: Self { Self(position: 0) }
    public static var center: Self { Self(position: 1) }
    public static var bottom: Self { Self(position: 2) }
}

@frozen public struct Alignment {
    public let horizontal: HorizontalAlignment
    public let vertical: VerticalAlignment
    public init(horizontal: HorizontalAlignment, vertical: VerticalAlignment) {
        self.horizontal = horizontal
        self.vertical = vertical
    }

    func dx(_ space: Double) -> Double { Double(horizontal.position) * 0.5 * space }
    func dy(_ space: Double) -> Double { Double(vertical.position) * 0.5 * space }
    public static var topLeading: Self { Self(horizontal: .leading, vertical: .top) }
    public static var top: Self { Self(horizontal: .center, vertical: .top) }
    public static var topTrailing: Self { Self(horizontal: .trailing, vertical: .top) }
    public static var leading: Self { Self(horizontal: .leading, vertical: .center) }
    public static var center: Self { Self(horizontal: .center, vertical: .center) }
    public static var trailing: Self { Self(horizontal: .trailing, vertical: .center) }
    public static var bottomLeading: Self { Self(horizontal: .leading, vertical: .bottom) }
    public static var bottom: Self { Self(horizontal: .center, vertical: .bottom) }
    public static var bottomTrailing: Self { Self(horizontal: .trailing, vertical: .bottom) }
}

@frozen public enum Edge {
    case top, leading, bottom, trailing
    @frozen public struct Set: OptionSet, Sendable {
        public let rawValue: Int8
        public init(rawValue: Int8) { self.rawValue = rawValue }
        public init(_ edge: Edge) {
            switch edge {
            case .top: self = .top
            case .leading: self = .leading
            case .bottom: self = .bottom
            case .trailing: self = .trailing
            }
        }
        public static var top: Self { Self(rawValue: 1) }
        public static var leading: Self { Self(rawValue: 2) }
        public static var bottom: Self { Self(rawValue: 4) }
        public static var trailing: Self { Self(rawValue: 8) }
        public static var horizontal: Self { [.leading, .trailing] }
        public static var vertical: Self { [.top, .bottom] }
        public static var all: Self { [.horizontal, .vertical] }
    }
}

extension UnitPoint {
    public static var topLeading: Self { Self(x: 0, y: 0) }
    public static var center: Self { Self(x: 0.5, y: 0.5) }
    public static var bottomTrailing: Self { Self(x: 1, y: 1) }
}
