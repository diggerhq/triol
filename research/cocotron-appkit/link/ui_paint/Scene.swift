// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import CoreGraphics

private func label(_ string: String, _ size: CGFloat, _ color: Color, bold: Bool = false) -> Text {
    Text(string).font(.system(size: size, weight: bold ? .bold : .regular)).foregroundColor(color)
}

public func scene(_ alternate: Bool) -> some View {
    let navy = Color(red: 0.06, green: 0.1, blue: 0.17)
    let accent = alternate ? Color(red: 1, green: 0.67, blue: 0.36) : Color(red: 0.31, green: 0.9, blue: 0.76)
    let muted = Color(red: 0.68, green: 0.75, blue: 0.84)
    let title = label("Hello, ", 44, .white, bold: true) +
                label(alternate ? "Swift" : "Tirol", 44, accent, bold: true)
    let mark = HStack(alignment: .bottom, spacing: 3) {
        TupleView((accent.frame(width: 5, height: 8),
                   accent.frame(width: 5, height: 18),
                   accent.frame(width: 5, height: 13)))
    }
    let tag = HStack(spacing: 12) {
        TupleView((mark, label("SWIFTUI   /   HOST PROBE", 14, muted, bold: true)))
    }
    let copy = VStack(alignment: .leading, spacing: 12) {
        TupleView((tag, title, label("Text and Color   ·   CPU raster", 18, muted)))
    }
    return ZStack(alignment: .topLeading) {
        TupleView((navy, copy.padding(.leading, 32).padding(.top, 28)))
    }
}
