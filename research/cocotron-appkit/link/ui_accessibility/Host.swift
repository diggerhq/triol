// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics

private func render<V: View>(_ view: V) -> _ViewOutputs.Node {
    V._makeView(view: .init(view), inputs: .init(environment: EnvironmentValues())).node
}

@main struct Tests {
    static func main() {
        var value = 3
        let key: LocalizedStringKey = "volume"
        let item = Text("visible").accessibilityLabel(key).accessibilityValue(String(value))
            .accessibilityHint("adjust" as LocalizedStringKey)
            .accessibilityAddTraits(.isButton).accessibilityAddTraits(.updatesFrequently)
            .accessibilityAdjustableAction { value += $0 == .increment ? 1 : -1 }
        let node = render(item)
        let element = node.accessibleElements[0]
        precondition(element.label == "volume" && element.value == "3" && element.hint == "adjust")
        precondition(element.traits.contains([.isButton, .isStaticText, .updatesFrequently]))
        precondition(element.adjust(.increment) && value == 4)
        precondition(element.adjust(.decrement) && value == 3)
        let changed = item.accessibilityLabel(String("new")).accessibilityHint(String("hint"))
            .accessibilityValue("five" as LocalizedStringKey)
        let replacement = render(changed).accessibleElements[0]
        precondition(replacement.label == "new" && replacement.hint == "hint" && replacement.value == "five")
        precondition(render(item).accessibleElements[0].label == "volume")

        let hidden = item.accessibilityHidden(true)
        precondition(render(hidden).accessibleElements.isEmpty)
        let layout = LayoutResult.fit(render(hidden)) { runs, _, _ in
            precondition(runs.map(\.string).joined() == "visible")
            return (23, 10)
        }!
        precondition(layout.width == 23 && layout.height == 10 && layout.leaves.count == 1)
        let pair = TupleView((Text("first"), hidden, item))
        let container = render(pair.accessibilityElement(children: .contain)).accessibleElements[0]
        precondition(container.children.map(\.label) == ["first", "volume"])
        precondition(!container.adjust(.increment) && value == 3)
        let combined = render(pair.accessibilityElement(children: .combine)).accessibleElements[0]
        precondition(combined.children.isEmpty && combined.label == "first, volume")
        precondition(combined.adjust(.increment) && value == 4)
        let ignored = render(pair.accessibilityElement(children: .ignore).accessibilityLabel(String("group"))).accessibleElements[0]
        precondition(ignored.children.isEmpty && ignored.label == "group" && !ignored.adjust(.increment))
        let stack = HStack(spacing: 0) { pair.accessibilityElement(children: .combine) }
        let row = render(stack)
        let fitted = LayoutResult.fit(row) { _, _, _ in (10, 4) }!
        precondition(fitted.width == 30 && fitted.leaves.map(\.x) == [0, 10, 20])
        precondition(row.accessibleElements.map(\.label) == ["first, volume"])
        let conflict = TupleView((item, item)).accessibilityElement(children: .combine)
        precondition(!render(conflict).accessibleElements[0].adjust(.increment) && value == 4)
        print("PASS accessibility labels, traits, adjustment selection, hidden layout and child grouping")
    }
}
