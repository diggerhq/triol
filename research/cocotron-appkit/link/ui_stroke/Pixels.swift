// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics

func checkPixels() {
    effects()
    let red = Rectangle().fill(Color.red)
    let clipped = render(scene(red.clipShape(Circle())))!
    let hit = render(scene(red.contentShape(Circle())))!
    precondition(hit == render(scene(red)) && hit != clipped)
    precondition(pixel(clipped, 1, 4)[3] == 0 && pixel(clipped, 6, 4)[3] == 255)
    let after = render(scene(red.offset(x: 3).clipShape(Circle())))!
    let before = render(scene(red.clipShape(Circle()).offset(x: 3)))!
    precondition(pixel(after, 4, 4)[3] == 255 && pixel(before, 4, 4)[3] == 0)
    let nested = render(scene(red.clipShape(Circle()).clipShape(Rectangle().inset(by: 1))))!
    precondition(pixel(nested, 6, 0)[3] == 0 && pixel(nested, 6, 4)[3] == 255)

    let rect = Rectangle().inset(by: 2)
    let style = StrokeStyle(lineWidth: 2)
    let border = render(scene(rect.stroke(style: style).fill(Color.blue)))!
    precondition(pixel(border, 6, 2) == [0,0,255,255] && pixel(border, 6, 4)[3] == 0)
    let cut = render(scene(rect.trim(from: 0, to: 0.25).stroke(style: style).fill(Color.blue)))!
    precondition(pixel(cut, 7, 2)[3] == 255 && pixel(cut, 8, 2)[3] == 0 && pixel(cut, 6, 6)[3] == 0)
    let dashed = render(scene(rect.stroke(style: .init(lineWidth: 2, dash: [2,2])).fill(Color.blue)))!
    precondition(pixel(dashed, 3, 2)[3] == 255 && pixel(dashed, 4, 2)[3] == 0)
    let bottom = render(scene(Circle().trim(to: 0.5).fill(Color.red)))!
    precondition(pixel(bottom, 6, 6)[3] == 255 && pixel(bottom, 6, 2)[3] == 0)
    let hard = render(scene(Circle().fill(Color.red, style: .init(antialiased: false))))!
    precondition(hard != clipped && pixel(hard, 3, 0)[3] == 0)

    let backdrop: (Double, Double) -> Color? = { x, _ in x < 6 ? .black : .white }
    let regular = Rectangle().fill(Material.regular)
    let thin = Rectangle().fill(Material.ultraThin)
    precondition(render(scene(regular)) == nil)
    let a = render(scene(regular, backdrop: backdrop))!
    let b = render(scene(thin, backdrop: backdrop))!
    precondition(pixel(a, 0, 4)[0] == 87 && pixel(b, 0, 4)[0] == 31)
    precondition(pixel(a, 4, 4)[0] > 87 && pixel(b, 4, 4)[0] == 31)
    precondition(pixel(a, 11, 4) == [255,255,255,255])
    precondition(render(scene(regular, backdrop: { _, _ in .black })) != a)
    print("PASS stroke, trim, clipping, independent hit shapes, explicit backdrop and storage")
}
