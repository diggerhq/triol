// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics
import struct Foundation.CGPoint

private func mount<V: View>(_ view: V) -> PointerSession {
    var environment = EnvironmentValues()
    environment.onButton { _ in fatalError("menu button leaked into base view") }
    let output = V._makeView(view: .init(view), inputs: .init(environment: environment))
    let layout = LayoutResult.fit(output.node, width: 8, height: 4) { _, _, _ in (4, 2) }!
    return PointerSession(layout)
}

private func label(_ node: _ViewOutputs.Node) -> String {
    node.accessibleElements.compactMap(\.label).joined()
}

@main struct Tests {
    static func main() {
        precondition(MemoryLayout<_HoverRegionModifier>.size == 16)
        precondition(MemoryLayout<_HoverRegionModifier>.alignment == 8)
        var events = [String]()
        var actions = [Int]()
        let icon = Color.red.onHover { events.append($0 ? "in" : "out") }
            .onTapGesture { actions.append(0) }
            .contextMenu {
                Button("First") { actions.append(1) }
                Button("Second") { actions.append(2) }
            }
        let session = mount(icon.offset(x: 3, y: 1))
        session.move(x: 2, y: 1)
        session.move(x: 3, y: 1)
        session.move(x: 10, y: 4)
        session.move(x: 11, y: 4)
        session.exit()
        precondition(events == ["in", "out"])
        precondition(!session.secondaryClick(x: 2, y: 2))
        precondition(session.secondaryClick(x: 3, y: 1))
        precondition(session.menuLabels.map(label) == ["First", "Second"])
        precondition(!session.select(-1) && !session.select(2) && actions.isEmpty)
        session.dismiss()
        precondition(!session.select(0) && session.menuLabels.isEmpty)
        precondition(session.secondaryClick(x: 4, y: 2) && session.select(1))
        precondition(!session.select(1) && actions == [2])
        let gesture = GestureSession(icon, local: .zero)
        gesture.down(.zero)
        gesture.up(.zero, taps: 1)
        precondition(actions == [2, 0])

        for choice in [nil, 7] as [Int?] {
            let menu = mount(Color.blue.contextMenu {
                if let choice { Button("Copy") { actions.append(choice) } }
            })
            precondition(menu.secondaryClick(x: 0, y: 0) == (choice != nil))
            precondition(menu.select(0) == (choice != nil))
        }
        precondition(actions == [2, 0, 7])
        events = []
        let row = HStack(spacing: 0) {
            TupleView((Color.red.frame(width: 4).onHover { events.append("left \($0)") },
                       Color.blue.frame(width: 4).onHover { events.append("right \($0)") }))
        }.onHover { events.append("row \($0)") }
        let nested = mount(row)
        nested.move(x: 1, y: 1)
        nested.move(x: 4, y: 1)
        nested.exit()
        nested.exit()
        precondition(events == ["row true", "left true", "left false", "right true", "right false", "row false"])
        events = []
        for blocked in [mount(icon.hidden()), mount(icon.allowsHitTesting(false)), mount(icon.overlay(Color.blue))] {
            blocked.move(x: 1, y: 1)
            precondition(!blocked.secondaryClick(x: 1, y: 1))
        }
        precondition(events.isEmpty)
        let live = mount(icon.overlay(Color.blue.allowsHitTesting(false)))
        live.move(x: 1, y: 1)
        live.move(x: .nan, y: 1)
        precondition(events == ["in", "out"])
        events = []
        weak var pointer: PointerSession?
        let reentrant = mount(Color.red.onHover { entered in
            events.append("hover \(entered)")
            if entered { pointer?.exit() }
        }.compositingGroup())
        pointer = reentrant
        reentrant.move(x: 2, y: 1)
        precondition(events == ["hover true", "hover false"])
        print("PASS hover boundaries, nesting, hit testing, menu labels, cancellation, selection and taps")
    }
}
