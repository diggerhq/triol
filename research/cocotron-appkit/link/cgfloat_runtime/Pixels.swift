// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
import OverlayABI

@inline(never)
private func accepts<T: Codable>(_ value: T) -> Bool {
    let erased: any Encodable = value
    let type: any Decodable.Type = T.self
    return Swift.type(of: erased) == type
}

@inline(never)
private func equal<T: Equatable>(_ a: T, _ b: T) -> Bool {
    let erased: any Equatable = a
    return Swift.type(of: erased) == T.self && a == b
}

@_cdecl("paintGeometry")
public func paintGeometry(_ context: CGContext, _ image: CGImage, _ tiled: Int32) -> Int32 {
    let rect = CGRectMake(1, 0, 2, 1)
    guard accepts(rect), accepts(rect.size), equal(rect.size, CGSizeMake(2, 1)) else { return 10 }
    let clear = CGColor.clear
    guard CGColorGetAlpha(clear) == 0, CGColorGetNumberOfComponents(clear) == 4,
          let values = CGColorGetComponents(clear),
          values[0] == 0, values[1] == 0, values[2] == 0 else { return 11 }
    CGContextSetFillColorWithColor(context, clear)
    CGContextFillRect(context, CGRectMake(0, 0, 6, 2))
    context.draw(image, in: rect, byTiling: tiled != 0)
    return 0
}
