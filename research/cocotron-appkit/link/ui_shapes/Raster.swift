// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics
import LeafRaster

// Average premultiplied subpixels, then submit straight RGBA once per pixel
// to the shared source-over compositor. Failure discards the whole canvas.
private func render(_ result: LayoutResult) -> [UInt8]? {
    guard let canvas = leaf_create(12, 8) else { return nil }
    defer { leaf_free(canvas) }
    func byte(_ x: Double) -> UInt8 { UInt8(min(1, max(0, x)) * 255 + 0.5) }
    for leaf in result.leaves {
        guard case .layout(.shape(let paint), _) = leaf.node else { return nil }
        for y: Int32 in 0..<8 {
            for x: Int32 in 0..<12 {
                var r = 0.0, g = 0.0, b = 0.0, a = 0.0
                for j in 0..<4 {
                    for i in 0..<4 {
                        let u = Double(x) + (Double(i) + 0.5) / 4 - leaf.x
                        let v = Double(y) + (Double(j) + 0.5) / 4 - leaf.y
                        guard let c = paint.sample(x: u, y: v, width: leaf.width, height: leaf.height),
                              c.red.isFinite, c.green.isFinite, c.blue.isFinite, c.opacity.isFinite
                        else { return nil }
                        a += c.opacity
                        r += c.red * c.opacity
                        g += c.green * c.opacity
                        b += c.blue * c.opacity
                    }
                }
                if a > 0 {
                    leaf_fill(canvas, x, y, x + 1, y + 1,
                              LeafColor(r: byte(r/a), g: byte(g/a), b: byte(b/a), a: byte(a/16)))
                }
            }
        }
    }
    return Array(UnsafeBufferPointer(start: leaf_pixels(canvas), count: 12 * 8 * 4))
}

private func pixel(_ bytes: [UInt8], _ x: Int, _ y: Int) -> [UInt8] {
    let offset = 4 * (12 * y + x)
    return Array(bytes[offset..<(offset + 4)])
}

@main struct Controls {
    static func main() {
        exercise()
        let blue = Rectangle().fill(Color.blue)
        let red = RoundedRectangle(cornerRadius: 4).fill(Color.red.opacity(0.5))
        let frame = render(layout(ZStack { TupleView((blue, red)) }))!
        precondition(pixel(frame, 0, 0) == [0, 0, 255, 255])
        precondition(pixel(frame, 6, 4) == [128, 0, 127, 255])
        let edge = pixel(frame, 1, 0)
        precondition(edge[0] > 0 && edge[0] < 128 && Int(edge[0]) + Int(edge[2]) == 255)
        let reversed = render(layout(ZStack { TupleView((red, blue)) }))!
        precondition(reversed == render(layout(blue)) && reversed != frame)
        let shifted = render(layout(Circle().fill(Color.red).offset(x: 2)))!
        precondition(pixel(shifted, 2, 4)[3] == 0 && pixel(shifted, 8, 4)[3] == 255)
        let relative = Rectangle().fill(HierarchicalShapeStyle.secondary)
            .foregroundStyle(Color.blue)
        precondition(pixel(render(layout(relative))!, 5, 4) == [0, 0, 153, 153])
        let backdrop = Rectangle().fill(BackgroundStyle())
        precondition(pixel(render(layout(backdrop, .dark))!, 0, 0) == [0, 0, 0, 255])
        precondition(pixel(render(layout(backdrop, .light))!, 0, 0) == [255, 255, 255, 255])
        let ramp = LinearGradient(gradient: .init(colors: [.black, .white]),
                                  startPoint: .init(x: 0, y: 0), endPoint: .init(x: 1, y: 0))
        let bytes = render(layout(Capsule().inset(by: 1).fill(AnyShapeStyle(ramp))))!
        precondition(pixel(bytes, 0, 4)[3] == 0 && pixel(bytes, 11, 4)[3] == 0)
        precondition(pixel(bytes, 3, 4)[0] < pixel(bytes, 8, 4)[0])
        let broken = LinearGradient(gradient: .init(colors: []),
                                    startPoint: .init(x: 0, y: 0), endPoint: .init(x: 1, y: 0))
        precondition(render(layout(Rectangle().fill(broken))) == nil)
        print("PASS shared raster edges, offset, source-over order, gradient, inset and invalid paint")
    }
}
