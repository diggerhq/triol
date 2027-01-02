// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics
import struct Foundation.CGSize

private func render<V: View>(_ view: V) -> _ViewOutputs {
    V._makeView(view: .init(view), inputs: .init(environment: .init()))
}

private func size<V: View>(_ view: V) -> [Double] {
    let r = LayoutResult.fit(render(view).node, width: nil, height: nil) { runs, _, _ in
        (Double(2 * runs.map(\.string).joined().count), 4)
    }!
    return [r.width, r.height]
}

private func pixels<V: View>(_ view: V, _ scheme: ColorScheme = .light) -> (width: Int, height: Int, at: (Int, Int) -> [UInt8]) {
    var environment = EnvironmentValues()
    environment.colorScheme = scheme
    let p = ImageRenderer(content: view).raster(environment: environment)!
    return (p.width, p.height, { x, y in
        let i = 4 * (y * p.width + x)
        return Array(p.bytes[i..<i + 4])
    })
}

private func square(_ color: Color, _ side: CGFloat = 4) -> some View { color.frame(width: side, height: side) }

private func pair<A: View, B: View>(_ a: A, _ b: B) -> some View {
    ZStack(alignment: .topLeading) { TupleView((a, b)) }
}

private func halves() -> some View {
    HStack(spacing: 0) { TupleView((Color.red.frame(width: 2, height: 4), Color.blue.frame(width: 2, height: 4))) }
}

@main struct Tests {
    static func main() {
        // Opacity on a group fades the flattened layer: where the squares
        // overlap only the top one shows. Without it each leaf fades alone.
        let overlap = pair(square(.red), square(.blue).offset(x: 2))
        let apart = pixels(overlap.opacity(0.5))
        precondition(apart.at(3, 0) == [85, 0, 170, 192])
        let grouped = pixels(overlap.compositingGroup().opacity(0.5))
        precondition(grouped.at(3, 0) == [0, 0, 255, 128])
        precondition(grouped.at(0, 0) == [255, 0, 0, 128])
        precondition(apart.at(0, 0) == grouped.at(0, 0))

        // Effects keep the content's layout.
        precondition(size(square(.red).shadow(radius: 3)) == [4, 4])
        // Shadows compare by color, radius and both offset components.
        let effect = _ShadowEffect(color: .red, radius: 1, offset: CGSize(width: 1, height: 2))
        precondition(effect == _ShadowEffect(color: .red, radius: 1, offset: CGSize(width: 1, height: 2)))
        precondition(effect != _ShadowEffect(color: .red, radius: 1, offset: CGSize(width: 1, height: 3)))
        precondition(effect != _ShadowEffect(color: .blue, radius: 1, offset: CGSize(width: 1, height: 2)))
        precondition(size(square(.red).blur(radius: 3)) == [4, 4])
        precondition(size(square(.red).rotationEffect(Angle(degrees: 30))) == [4, 4])
        precondition(size(square(.red).mask(square(.black, 2))) == [4, 4])

        // A hard shadow sits at its offset, under the content, in the resolved color.
        let lit = square(.red).padding(4)
        let hard = pixels(lit.shadow(color: .black, radius: 0, x: 2, y: 2))
        precondition(hard.at(9, 9) == [0, 0, 0, 255])
        precondition(hard.at(5, 5) == [255, 0, 0, 255])
        precondition(hard.at(1, 1) == [0, 0, 0, 0])
        precondition(pixels(lit.shadow(radius: 0, x: 2, y: 2)).at(9, 9) == [0, 0, 0, 84])
        let primary = lit.shadow(color: .primary, radius: 0, x: 2, y: 2)
        precondition(pixels(primary, .dark).at(9, 9) == [255, 255, 255, 255])
        precondition(pixels(primary, .light).at(9, 9) == [0, 0, 0, 255])
        // A soft shadow fades with distance.
        let soft = pixels(lit.shadow(color: .black, radius: 2, x: 2, y: 2))
        precondition(soft.at(10, 6)[3] > soft.at(11, 6)[3] && soft.at(11, 6)[3] > 0)

        // Blur spreads within three sigma (radius / 2), evenly.
        let blurred = pixels(lit.blur(radius: 2))
        precondition(blurred.at(6, 6)[3] < 255 && blurred.at(6, 6)[3] > 128)
        precondition(blurred.at(1, 6)[3] > 0 && blurred.at(0, 6) == [0, 0, 0, 0])
        precondition(blurred.at(3, 6) == blurred.at(8, 6))
        precondition(blurred.at(6, 6)[0] == 255 && blurred.at(3, 6)[0] == 255)
        precondition(pixels(lit).at(3, 6) == [0, 0, 0, 0])
        // An opaque blur stays inside its rect at full alpha and mixes colors.
        let opaque = pixels(halves().blur(radius: 2, opaque: true))
        precondition(opaque.at(0, 0)[3] == 255 && opaque.at(3, 3)[3] == 255)
        precondition(opaque.at(1, 1)[2] > 0 && opaque.at(1, 1)[0] > opaque.at(1, 1)[2])
        precondition(pixels(halves().blur(radius: 2)).at(0, 0)[3] < 255)

        // Rotation turns the pixels about the anchor, clockwise for positive angles.
        let upright = pixels(halves())
        precondition(upright.at(0, 0) == [255, 0, 0, 255] && upright.at(3, 0) == [0, 0, 255, 255])
        let half = pixels(halves().rotationEffect(Angle(degrees: 180)))
        precondition(half.at(0, 0) == [0, 0, 255, 255] && half.at(3, 0) == [255, 0, 0, 255])
        let quarter = pixels(halves().rotationEffect(Angle(degrees: 90)))
        precondition(quarter.at(1, 0) == [255, 0, 0, 255] && quarter.at(1, 3) == [0, 0, 255, 255])
        let corner = pixels(halves().rotationEffect(Angle(degrees: 90), anchor: .topLeading))
        precondition(corner.at(0, 0) == [0, 0, 0, 0])

        // A mask keeps the content where the mask is opaque, scaled by its alpha.
        let masked = pixels(square(.red).mask(square(Color(white: 0, opacity: 0.5), 2)))
        precondition(masked.at(1, 1) == [255, 0, 0, 128] && masked.at(2, 2) == [255, 0, 0, 128])
        precondition(masked.at(0, 0) == [0, 0, 0, 0] && masked.at(3, 3) == [0, 0, 0, 0])
        let aligned = pixels(square(.red).mask(alignment: .topLeading) { square(.black, 2) })
        precondition(aligned.at(0, 0) == [255, 0, 0, 255] && aligned.at(3, 3) == [0, 0, 0, 0])
        // The mask is not content for accessibility.
        let labels = render(Text("shown").mask(Text("mask"))).node.accessibleElements.map(\.label)
        precondition(labels == ["shown"])

        // Blend modes, W3C formulas, over an opaque backdrop.
        func blend(_ back: Color, _ front: Color, _ mode: BlendMode) -> [UInt8] {
            pixels(pair(square(back), square(front).blendMode(mode))).at(1, 1)
        }
        let pink = Color(red: 1, green: 0.5, blue: 1), lime = Color(red: 0.5, green: 1, blue: 0)
        precondition(blend(pink, lime, .normal) == [128, 255, 0, 255])
        precondition(blend(pink, lime, .multiply) == [128, 128, 0, 255])
        precondition(blend(pink, pink, .multiply) == [255, 64, 255, 255])
        precondition(blend(pink, lime, .screen) == [255, 255, 255, 255])
        // Layers hold bytes, so the halves read as 128 / 255.
        precondition(blend(pink, lime, .difference) == [127, 127, 255, 255])
        precondition(blend(pink, lime, .darken) == [128, 128, 0, 255])
        precondition(blend(.gray, .red, .color) == [255, 74, 74, 255])
        precondition(blend(.red, .blue, .plusLighter) == [255, 0, 255, 255])
        precondition(blend(.red, .blue, .destinationOut) == [0, 0, 0, 0])
        precondition(blend(.red, .blue, .destinationOver) == [255, 0, 0, 255])
        // Blending reads only what lies under the layer.
        precondition(pixels(square(lime).blendMode(.multiply)).at(1, 1) == [128, 255, 0, 255])
        print("PASS effects")
    }
}
