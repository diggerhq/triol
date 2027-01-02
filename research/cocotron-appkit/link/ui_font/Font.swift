// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
#if os(macOS)
import FontCT
#endif

public struct Font: Equatable {
    public enum Design: Sendable { case `default`, serif, rounded, monospaced }
    public enum TextStyle: Sendable {
        case title, headline, subheadline, body, callout, caption, caption2

        // Desktop reference sizes in points at scale 1.
        fileprivate var points: Double {
            switch self {
            case .title: 22
            case .headline, .body: 13
            case .subheadline: 11
            case .callout: 12
            case .caption: 10
            case .caption2: 10
            }
        }
    }

    public struct Weight: Equatable, Sendable {
        private let value: Double
        private init(_ value: Double) { self.value = value }
        public static let light = Self(-0.4)
        public static let regular = Self(0)
        public static let medium = Self(0.23)
        public static let semibold = Self(0.3)
        public static let bold = Self(0.4)
    }

    private enum Source: Equatable {
        case style(TextStyle)
        case fixed(CoreGraphics.CGFloat)
        #if os(macOS)
        case face(CTFont)
        #endif

        static func == (lhs: Self, rhs: Self) -> Bool {
            switch (lhs, rhs) {
            case let (.style(a), .style(b)): a == b
            case let (.fixed(a), .fixed(b)): a == b
            #if os(macOS)
            case let (.face(a), .face(b)): a === b
            #endif
            default: false
            }
        }
    }

    private final class Descriptor {
        let source: Source
        let weight: Weight
        let design: Design

        init(_ source: Source, _ weight: Weight, _ design: Design) {
            self.source = source
            self.weight = weight
            self.design = design
        }
    }

    private let descriptor: Descriptor
    private init(_ source: Source, _ weight: Weight, _ design: Design) {
        descriptor = Descriptor(source, weight, design)
    }

    public static func == (a: Self, b: Self) -> Bool {
        a.descriptor.source == b.descriptor.source &&
        a.descriptor.weight == b.descriptor.weight && a.descriptor.design == b.descriptor.design
    }

    public static func system(_ style: TextStyle, design: Design? = nil, weight: Weight? = nil) -> Self {
        Self(.style(style), weight ?? (style == .headline ? .semibold : .regular), design ?? .default)
    }

    public static func system(size: CoreGraphics.CGFloat, weight: Weight? = nil,
                              design: Design? = nil) -> Self {
        Self(.fixed(size), weight ?? .regular, design ?? .default)
    }

    #if os(macOS)
    public init(_ font: CTFont) {
        let traits = CTFontGetSymbolicTraits(font)
        self.init(.face(font), traits.contains(.traitBold) ? .bold : .regular,
                  traits.contains(.traitMonoSpace) ? .monospaced : .default)
    }
    #endif

    public static var title: Self { .system(.title) }
    public static var headline: Self { .system(.headline) }
    public static var subheadline: Self { .system(.subheadline) }
    public static var body: Self { .system(.body) }
    public static var callout: Self { .system(.callout) }
    public static var caption: Self { .system(.caption) }
    public static var caption2: Self { .system(.caption2) }

    public func weight(_ weight: Weight) -> Self {
        Self(descriptor.source, weight, descriptor.design)
    }
    public func bold() -> Self { weight(.bold) }
    public func monospaced() -> Self {
        Self(descriptor.source, descriptor.weight, .monospaced)
    }

    @_spi(Tirol) public func resolved(scale: Double) -> (points: Double, weight: Weight, design: Design) {
        precondition(scale.isFinite && scale > 0)
        let points: Double
        switch descriptor.source {
        case .style(let style): points = style.points * scale
        case .fixed(let size): points = size.native
        #if os(macOS)
        case .face(let font): points = CTFontGetSize(font).native
        #endif
        }
        return (points, descriptor.weight, descriptor.design)
    }
}

private enum FontKey: EnvironmentKey {
    static var defaultValue: Font? { nil }
}

extension EnvironmentValues {
    public var font: Font? {
        get { self[FontKey.self] }
        set { self[FontKey.self] = newValue }
    }
}
