// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics
#if os(macOS)
import HostingKit
#else
import struct Foundation.CGPoint
import struct Foundation.CGSize
#endif

private func point(_ x: Double, _ y: Double) -> CGPoint {
    #if os(macOS)
    CGPoint(x: CGFloat(x), y: CGFloat(y))
    #else
    CGPoint(x: x, y: y)
    #endif
}

private func check(_ value: DragGesture.Value, _ x: Double, _ y: Double, _ dx: Double, _ dy: Double) {
    let p = value.location, t = value.translation
    #if os(macOS)
    precondition(p.x.native == x && p.y.native == y && t.width.native == dx && t.height.native == dy)
    #else
    precondition(p.x == x && p.y == y && t.width == dx && t.height == dy)
    #endif
}

public func exercise() {
    let origin = point(100, 40), start = point(110, 60), edge = point(113, 56)
    var changes: [DragGesture.Value] = [], ends: [DragGesture.Value] = []
    let drag = DragGesture(minimumDistance: .init(5), coordinateSpace: .local)
        .onChanged { changes.append($0) }.onEnded { ends.append($0) }
    let label = Text(String("divider"))
    let session = GestureSession(label.gesture(drag, including: .all), local: origin)
    session.move(edge)
    session.down(start)
    session.move(point(113, 57))
    session.up(start)
    precondition(changes.isEmpty && ends.isEmpty)
    session.down(start)
    session.move(edge)
    session.move(edge)
    session.move(start)
    session.up(point(108, 62))
    session.up(edge)
    precondition(changes.count == 2 && ends.count == 1)
    check(changes[0], 13, 16, 3, -4)
    check(changes[1], 10, 20, 0, 0)
    check(ends[0], 8, 22, -2, 2)
    session.down(start)
    session.move(edge)
    session.cancel()
    session.up(edge)
    precondition(ends.count == 1 && changes.count == 3 && changes[0] == changes[2])
    session.down(start)
    session.move(point(.nan, 1))
    session.up(edge)
    precondition(ends.count == 1)
    session.down(start)
    session.up(edge)
    precondition(ends.count == 2 && ends.last == changes.first)

    var events: [String] = []
    func immediate(_ name: String, _ space: CoordinateSpace) -> some Gesture {
        DragGesture(minimumDistance: .init(0), coordinateSpace: space)
            .onChanged { value in
                if space == .global { check(value, 110, 60, 0, 0) }
                else { check(value, 2, 3, 0, 0) }
                events.append(name)
            }.onEnded { _ in events.append("end") }
    }
    let inner = label.gesture(immediate("inner", .global))
    let outer = immediate("outer", .named("pane"))
    func click<V: View>(_ view: V) {
        let control = GestureSession(view, local: origin, named: ["pane": point(108, 57)])
        control.down(start)
        control.up(start, taps: 1)
    }
    click(inner.gesture(outer))
    click(inner.highPriorityGesture(outer))
    click(inner.highPriorityGesture(outer, including: .subviews))
    click(inner.gesture(outer, including: .gesture))
    click(inner.gesture(outer, including: .none))
    click(label.gesture(immediate("missing", .named("absent"))))
    precondition(events == ["inner", "end", "outer", "end", "inner", "end", "outer", "end"])

    var taps = 0
    let tap = GestureSession(label.onTapGesture(count: 2) { taps += 1 }.gesture(drag), local: origin)
    tap.down(start)
    tap.up(start, taps: 1)
    tap.down(start)
    tap.move(edge)
    tap.up(start, taps: 2)
    precondition(taps == 0 && ends.count == 3)
    tap.down(start)
    tap.up(start, taps: 2)
    precondition(taps == 1)
}

#if os(Linux)
@main struct Controls {
    static func main() {
        exercise()
        print("PASS drag threshold, coordinates, delivery, reset, masks, priority and taps")
    }
}
#endif
