// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI

func check(_ color: Color, _ r: Double, _ g: Double, _ b: Double, _ a: Double = 1,
           scheme: ColorScheme = .light) {
    guard let c = color.resolved(in: scheme) else { fatalError("missing RGB") }
    for (actual, expected) in [(c.red, r), (c.green, g), (c.blue, b), (c.opacity, a)] {
        precondition(abs(actual - expected) < 1e-10)
    }
}

check(Color(.sRGBLinear, red: 0.5, green: 0.003, blue: -0.5), 0.73535698305, 0.03876, -0.73535698305)
check(Color(.sRGB, red: 1.1, green: -0.2, blue: 0.1), 1.1, -0.2, 0.1)
check(.gray, 0.5, 0.5, 0.5)
check(.clear, 0, 0, 0, 0)
check(.orange, 1, 0.5, 0)
check(.cyan, 0, 1, 1)
check(.yellow, 1, 1, 0)
check(.blue, 0, 0, 1)
check(.red, 1, 0, 0)
let wheel = [(1,0,0), (1,1,0), (0,1,0), (0,1,1), (0,0,1), (1,0,1)]
for (i, rgb) in wheel.enumerated() {
    check(Color(hue: Double(i)/6, saturation: 1, brightness: 1),
          Double(rgb.0), Double(rgb.1), Double(rgb.2))
}
check(Color(hue: -0.25, saturation: 0.5, brightness: 0.8), 0.6, 0.4, 0.8)
check(Color(hue: 1.25, saturation: 0, brightness: 0.7), 0.7, 0.7, 0.7)
check(Color(white: 0.5, opacity: 0.8).opacity(0.5).opacity(0.25), 0.5, 0.5, 0.5, 0.1)
check(Color.primary.opacity(0.5), 0, 0, 0, 0.5)
check(Color.secondary.opacity(0.5), 1, 1, 1, 0.3, scheme: .dark)
check(.primary, 1, 1, 1, scheme: .dark)
check(.accentColor, 0, 122/255, 1)
check(.accentColor, 10/255, 132/255, 1, scheme: .dark)
precondition(Color.primary != .black && Color.white == Color(white: 1))
precondition(Color.red.opacity(1) == .red && Color.red.opacity(0.5) != .red)
var values = EnvironmentValues()
precondition(values.foregroundColor == nil && values.tintColor == nil)
values.foregroundColor = .primary
values.tintColor = .cyan
let original = values
values.tintColor = nil
values.colorScheme = .dark
precondition(original.tintColor == .cyan && values.tintColor == nil)
check(values.foregroundColor!, 1, 1, 1, scheme: values.colorScheme)
check(original.foregroundColor!, 0, 0, 0, scheme: original.colorScheme)
print("PASS RGB, HSB, opacity, appearance and environment snapshots")
