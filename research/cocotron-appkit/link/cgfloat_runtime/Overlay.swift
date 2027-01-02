// SPDX-License-Identifier: Apache-2.0
import OverlayABI

private func requireEnd(_ values: UnkeyedDecodingContainer) throws {
    guard values.isAtEnd else {
        throw DecodingError.dataCorruptedError(in: values, debugDescription: "Unexpected geometry component")
    }
}

extension CGSize: @retroactive Equatable, @retroactive Codable {
    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.width == rhs.width && lhs.height == rhs.height
    }

    public init(from decoder: Decoder) throws {
        self.init()
        var values = try decoder.unkeyedContainer()
        width = try values.decode(CGFloat.self)
        height = try values.decode(CGFloat.self)
        try requireEnd(values)
    }

    public func encode(to encoder: Encoder) throws {
        var values = encoder.unkeyedContainer()
        try values.encode(width)
        try values.encode(height)
    }
}

extension CGRect: @retroactive Codable {
    public init(from decoder: Decoder) throws {
        self.init()
        var values = try decoder.unkeyedContainer()
        var point = try values.nestedUnkeyedContainer()
        origin = CGPoint(x: try point.decode(CGFloat.self), y: try point.decode(CGFloat.self))
        try requireEnd(point)
        size = try values.decode(CGSize.self)
        try requireEnd(values)
    }

    public func encode(to encoder: Encoder) throws {
        var values = encoder.unkeyedContainer()
        var point = values.nestedUnkeyedContainer()
        try point.encode(origin.x)
        try point.encode(origin.y)
        try values.encode(size)
    }
}

#if !os(Linux)
extension CGColor {
    public static var clear: CGColor { CGColorCreateGenericRGB(0, 0, 0, 0)! }
}

extension CGContext {
    public func draw(_ image: CGImage, in rect: CGRect, byTiling: Bool = false) {
        if byTiling {
            CGContextDrawTiledImage(self, rect, image)
        } else {
            CGContextDrawImage(self, rect, image)
        }
    }
}
#endif
