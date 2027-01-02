// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
@_spi(Tirol) import SwiftUI

let styles: [(Font, Double)] = [
    (.title, 22), (.headline, 13), (.body, 13), (.subheadline, 11),
    (.callout, 12), (.caption, 10), (.caption2, 10),
]
for (style, size) in styles {
    precondition(style.resolved(scale: 1.5).points == size * 1.5)
}
precondition(Font.caption != .caption2)
precondition(Font.headline.resolved(scale: 1).weight == .semibold)
precondition(Font.body.resolved(scale: 1).weight == .regular)
let fixed = Font.system(size: CGFloat(13.25), weight: .light, design: .rounded)
let original = fixed.resolved(scale: 2)
precondition(original.points == 13.25 && original.weight == .light && original.design == .rounded)
let modified = fixed.bold().monospaced().weight(.medium)
precondition(modified == .system(size: 13.25, weight: .medium, design: .monospaced))
precondition(fixed.resolved(scale: 1).weight == .light)
precondition(Font.system(.body, design: .rounded, weight: .light).bold().resolved(scale: 2)
             == (26, .bold, .rounded))
precondition(Font.body != .system(size: 13))
var values = EnvironmentValues()
precondition(values.font == nil)
values.font = fixed
let snapshot = values
values.font = modified
precondition(snapshot.font == fixed && values.font == modified)
values.font = nil
precondition(values.font == nil && snapshot.font == fixed)
print("PASS semantic sizes, fixed points, modifiers, snapshots")
