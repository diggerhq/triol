// SPDX-License-Identifier: Apache-2.0
#if os(macOS)
import ColorKit
import CoreGraphics
#else
internal import Glibc
#endif

public struct Color: Equatable {
    public enum RGBColorSpace { case sRGB, sRGBLinear }

    @_spi(Tirol) public struct Components: Equatable {
        public let red, green, blue, opacity: Double
    }

    private enum Source: Equatable {
        case rgb(Components)
        case primary, secondary, accent
        #if os(macOS)
        case platform(NSColor)
        #endif

        static func == (a: Self, b: Self) -> Bool {
            switch (a, b) {
            case let (.rgb(x), .rgb(y)): x == y
            case (.primary, .primary), (.secondary, .secondary), (.accent, .accent): true
            #if os(macOS)
            case let (.platform(x), .platform(y)): x === y || x.isEqual(y)
            #endif
            default: false
            }
        }
    }

    private final class Storage {
        let source: Source
        let multiplier: Double
        init(_ source: Source, _ multiplier: Double) {
            self.source = source
            self.multiplier = multiplier
        }
    }

    private let storage: Storage
    private init(_ source: Source, multiplier: Double = 1) {
        storage = Storage(source, multiplier)
    }

    public static func == (a: Self, b: Self) -> Bool {
        a.storage.source == b.storage.source && a.storage.multiplier == b.storage.multiplier
    }

    private static func unit(_ x: Double) -> Double { min(1, max(0, x)) }

    public init(_ space: RGBColorSpace = .sRGB, red: Double, green: Double, blue: Double,
                opacity: Double = 1) {
        // Extended sRGB preserves out-of-gamut channels and the sign of linear values.
        func encode(_ x: Double) -> Double {
            if space == .sRGB { return x }
            if abs(x) <= 0.0031308 { return 12.92 * x }
            let encoded = 1.055 * pow(abs(x), 1 / 2.4) - 0.055
            return x < 0 ? -encoded : encoded
        }
        self.init(.rgb(Components(red: encode(red), green: encode(green), blue: encode(blue),
                                  opacity: Self.unit(opacity))))
    }

    public init(_ space: RGBColorSpace = .sRGB, white: Double, opacity: Double = 1) {
        self.init(space, red: white, green: white, blue: white, opacity: opacity)
    }

    public init(hue: Double, saturation: Double, brightness: Double, opacity: Double = 1) {
        let h = (hue - hue.rounded(.down)) * 6
        let v = Self.unit(brightness)
        let chroma = Self.unit(saturation) * v
        func channel(_ offset: Double) -> Double {
            let k = (h + offset).truncatingRemainder(dividingBy: 6)
            return v - chroma * Self.unit(min(k, 4 - k))
        }
        self.init(red: channel(5), green: channel(3), blue: channel(1), opacity: opacity)
    }

    public static var primary: Self { Self(.primary) }
    public static var secondary: Self { Self(.secondary) }
    public static var accentColor: Self { Self(.accent) }
    public static var clear: Self { Self(white: 0, opacity: 0) }
    public static var black: Self { Self(white: 0) }
    public static var white: Self { Self(white: 1) }
    public static var gray: Self { Self(white: 0.5) }
    public static var red: Self { Self(red: 1, green: 0, blue: 0) }
    public static var blue: Self { Self(red: 0, green: 0, blue: 1) }
    public static var cyan: Self { Self(red: 0, green: 1, blue: 1) }
    public static var orange: Self { Self(red: 1, green: 0.5, blue: 0) }
    public static var yellow: Self { Self(red: 1, green: 1, blue: 0) }

    public func opacity(_ opacity: Double) -> Self {
        Self(storage.source, multiplier: storage.multiplier * Self.unit(opacity))
    }

    @_spi(Tirol) public func resolved(in scheme: ColorScheme) -> Components? {
        let dark = scheme == .dark
        let base: Components
        switch storage.source {
        case .rgb(let value): base = value
        case .primary, .secondary:
            let white = dark ? 1.0 : 0.0
            base = Components(red: white, green: white, blue: white,
                              opacity: storage.source == .primary ? 1 : 0.6)
        case .accent:
            base = dark ? Components(red: 10/255, green: 132/255, blue: 1, opacity: 1)
                        : Components(red: 0, green: 122/255, blue: 1, opacity: 1)
        #if os(macOS)
        case .platform(let color):
            var rgba = [Double](repeating: 0, count: 4)
            guard TirolReadRGB(color, dark, &rgba) else { return nil }
            base = Components(red: rgba[0], green: rgba[1], blue: rgba[2], opacity: rgba[3])
        #endif
        }
        return Components(red: base.red, green: base.green, blue: base.blue,
                          opacity: base.opacity * storage.multiplier)
    }

    #if os(macOS)
    public init(nsColor: NSColor) { self.init(.platform(nsColor)) }
    public init(_ color: NSColor) { self.init(nsColor: color) }

    fileprivate func platformColor(_ appearance: NSAppearance) -> NSColor {
        if case .platform(let color) = storage.source {
            return TirolWithOpacity(color, storage.multiplier, appearance)
        }
        // Only platform colors can lack RGB components.
        let c = resolved(in: TirolIsDark(appearance) ? .dark : .light)!
        return NSColor(srgbRed: CGFloat(c.red), green: CGFloat(c.green),
                       blue: CGFloat(c.blue), alpha: CGFloat(c.opacity))
    }
    #endif
}

#if os(macOS)
extension NSColor {
    public convenience init(_ color: Color) {
        self.init(name: nil, dynamicProvider: { color.platformColor($0) })
    }
}
#endif

private enum ForegroundKey: EnvironmentKey {
    static var defaultValue: Color? { nil }
}
private enum TintKey: EnvironmentKey {
    static var defaultValue: Color? { nil }
}
extension EnvironmentValues {
    public var foregroundColor: Color? {
        get { self[ForegroundKey.self] }
        set { self[ForegroundKey.self] = newValue }
    }
    public var tintColor: Color? {
        get { self[TintKey.self] }
        set { self[TintKey.self] = newValue }
    }
}
