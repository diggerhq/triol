// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics

private func node<V: View>(_ view: V, _ scheme: ColorScheme = .light) -> _ViewOutputs.Node {
    var environment = EnvironmentValues()
    environment.colorScheme = scheme
    return V._makeView(view: .init(view), inputs: .init(environment: environment)).node
}

private func fit<V: View>(_ view: V, _ w: Double? = nil, _ h: Double? = nil,
                          _ scheme: ColorScheme = .light) -> LayoutResult? {
    LayoutResult.fit(node(view, scheme), width: w, height: h) { runs, _, _ in
        (Double(2 * runs.map(\.string).joined().count), 4)
    }
}

private func boxes(_ r: LayoutResult) -> [[Double]] {
    r.leaves.map { [$0.x, $0.y, $0.width, $0.height] }
}

private func tint(_ leaf: Placement) -> [Double] {
    guard case .color(let c) = leaf.node else { fatalError("color leaf") }
    return [c.red, c.green, c.blue, c.opacity]
}

private func pixels<V: View>(_ view: V, _ w: Double, _ h: Double) -> [[UInt8]] {
    let p = ImageRenderer(content: view).raster(width: w, height: h)!
    return stride(from: 0, to: p.bytes.count, by: 4).map { Array(p.bytes[$0..<$0 + 4]) }
}

private var red: Color { .red }
private var blue: Color { .blue }

@main struct Tests {
    static func main() {
        // Spacers take the main-axis space the other children leave.
        let bar = HStack(spacing: 0) { TupleView((red.frame(width: 4, height: 2), Spacer(), blue.frame(width: 2, height: 2))) }
        let wide = fit(bar, 20, 2)!
        precondition(wide.width == 20 && wide.height == 2 && boxes(wide) == [[0, 0, 4, 2], [18, 0, 2, 2]])
        // Without a main-axis proposal a spacer is its minimum, 8 by default.
        let ideal = fit(bar)!
        precondition(ideal.width == 14 && boxes(ideal)[1] == [12, 0, 2, 2])
        // Stack spacing still separates a spacer from its neighbours.
        let spaced = fit(HStack(spacing: 1) { TupleView((red.frame(width: 4, height: 2), Spacer(), blue.frame(width: 2, height: 2))) }, 20, 2)!
        precondition(boxes(spaced) == [[0, 0, 4, 2], [18, 0, 2, 2]])
        // Spacers split the remainder evenly, a larger minimum is honoured first.
        let split = fit(HStack(spacing: 0) { TupleView((Spacer(minLength: 0), red.frame(width: 2, height: 2), Spacer(minLength: 0))) }, 10, 2)!
        precondition(boxes(split) == [[4, 0, 2, 2]])
        let uneven = fit(HStack(spacing: 0) { TupleView((Spacer(minLength: 12), red.frame(width: 2, height: 2), Spacer(minLength: 0))) }, 20, 2)!
        precondition(boxes(uneven) == [[12, 0, 2, 2]])
        let crowded = fit(HStack(spacing: 0) { TupleView((Spacer(minLength: 10), red.frame(width: 4, height: 2), Spacer())) }, 20, 2)!
        precondition(crowded.width == 22 && boxes(crowded) == [[10, 0, 4, 2]])
        // In a vertical stack a spacer pushes along y and adds no width.
        let column = fit(VStack(alignment: .leading, spacing: 0) { TupleView((red.frame(width: 3, height: 2), Spacer(), blue.frame(width: 1, height: 1))) }, nil, 20)!
        precondition(column.width == 3 && column.height == 20 && boxes(column) == [[0, 0, 3, 2], [0, 19, 1, 1]])
        // Alone, a spacer takes its proposal and paints nothing; bad minimums fail.
        let alone = fit(Spacer(), 5, 7)!
        precondition(alone.width == 5 && alone.height == 7 && alone.leaves.isEmpty)
        precondition(fit(Spacer(minLength: -1), 5, 7) == nil)
        precondition(fit(HStack { TupleView((Spacer(minLength: .infinity), red)) }, 5, 7) == nil)

        // Dividers are one-point lines across the stack, tinted by the scheme.
        let row = fit(HStack(spacing: 0) { TupleView((red.frame(width: 4, height: 6), Divider(), red.frame(width: 4, height: 3))) })!
        precondition(row.width == 9 && row.height == 6 && boxes(row)[1] == [4, 0, 1, 6])
        precondition(tint(row.leaves[1]) == [0, 0, 0, 0.1])
        let tall = fit(HStack(spacing: 0) { TupleView((red.frame(width: 4, height: 6), Divider())) }, nil, 10)!
        precondition(tall.height == 10 && boxes(tall)[1] == [4, 0, 1, 10])
        let list = fit(VStack(spacing: 0) { TupleView((red.frame(width: 7, height: 2), Divider(), red.frame(width: 3, height: 2))) })!
        precondition(list.height == 5 && boxes(list)[1] == [0, 2, 7, 1])
        let dark = fit(Divider(), 6, nil, .dark)!
        precondition(dark.height == 1 && boxes(dark) == [[0, 0, 6, 1]] && tint(dark.leaves[0]) == [1, 1, 1, 0.1])

        // ForEach contributes one stack item per element, in data order.
        let each = ForEach([3, 1, 2], id: \.self) { n in red.frame(width: Double(n), height: 1) }
        let items = fit(VStack(alignment: .leading, spacing: 0) { each })!
        precondition(boxes(items) == [[0, 0, 3, 1], [0, 1, 1, 1], [0, 2, 2, 1]])
        let mixed = fit(HStack(spacing: 0) { TupleView((blue.frame(width: 1, height: 1), each)) })!
        precondition(mixed.width == 7 && boxes(mixed).map { $0[0] } == [0, 1, 4, 5])
        // The content closure is settable.
        var edited = each
        edited.content = { n in blue.frame(width: 1, height: Double(n)) }
        precondition(boxes(fit(HStack(alignment: .top, spacing: 0) { edited })!) == [[0, 0, 1, 3], [1, 0, 1, 1], [2, 0, 1, 2]])
        let made = ForEach(["a", "bb"], id: \.self) { s in Text(s) }
        precondition(boxes(fit(VStack(spacing: 0) { made })!) == [[1, 0, 2, 4], [0, 4, 4, 4]])
        precondition(fit(VStack { ForEach([Int](), id: \.self) { _ in red } })!.leaves.isEmpty)
        // Alone, ForEach overlays its items like a group.
        precondition(boxes(fit(each)!) == [[0, 0, 3, 1], [1, 0, 1, 1], [0.5, 0, 2, 1]])

        // Element identifiers and IDView are scroll targets.
        var proxy: ScrollViewProxy!
        let scroller = node(ScrollViewReader { p in
            proxy = p
            return ScrollView(.vertical, showsIndicators: false) {
                VStack(spacing: 0) {
                    TupleView((ForEach(["a", "b", "c"], id: \.self) { _ in red.frame(width: 2, height: 5) },
                               IDView(blue.frame(width: 2, height: 5), id: 7)))
                }
            }
        })
        func offset() -> Double { -LayoutResult.fit(scroller, width: 2, height: 4) { _, _, _ in nil }!.leaves[0].y }
        precondition(offset() == 0)
        proxy.scrollTo("b", anchor: UnitPoint(x: 0, y: 0))
        precondition(offset() == 5)
        proxy.scrollTo("c", anchor: UnitPoint(x: 0, y: 0))
        precondition(offset() == 10)
        proxy.scrollTo(7, anchor: UnitPoint(x: 0, y: 0))
        precondition(offset() == 15)
        proxy.scrollTo("a", anchor: UnitPoint(x: 0, y: 0))
        precondition(offset() == 0)
        precondition(boxes(fit(IDView(red.frame(width: 2, height: 3), id: "x"))!) == [[0, 0, 2, 3]])

        // zIndex reorders painting without moving anything.
        let layered = ZStack { TupleView((red.frame(width: 2, height: 2).zIndex(1), blue.frame(width: 2, height: 2))) }
        let stacked = fit(layered)!
        precondition(stacked.leaves.map(tint) == [[0, 0, 1, 1], [1, 0, 0, 1]])
        precondition(pixels(layered, 2, 2).allSatisfy { $0 == [255, 0, 0, 255] })
        precondition(pixels(ZStack { TupleView((red.frame(width: 2, height: 2), blue.frame(width: 2, height: 2))) }, 2, 2)
            .allSatisfy { $0 == [0, 0, 255, 255] })
        // Ties keep declaration order; negative values go below; traits pass
        // through other modifiers; positions stay in declaration order.
        let row3 = fit(HStack(spacing: 0) { TupleView((
            red.frame(width: 1, height: 1).zIndex(2).padding(0),
            blue.frame(width: 2, height: 1).zIndex(-1),
            red.frame(width: 3, height: 1),
            blue.frame(width: 4, height: 1))) })!
        precondition(boxes(row3) == [[1, 0, 2, 1], [3, 0, 3, 1], [6, 0, 4, 1], [0, 0, 1, 1]])
        // A nested stack keeps its own order: its child's zIndex does not lift it.
        let nested = fit(ZStack { TupleView((ZStack { red.frame(width: 1, height: 1).zIndex(5) }, blue.frame(width: 1, height: 1))) })!
        precondition(nested.leaves.map(tint) == [[1, 0, 0, 1], [0, 0, 1, 1]])
        precondition(fit(red.zIndex(.nan), 2, 2) == nil)

        // Optional content: nil paints nothing and adds no stack item.
        let none: Text? = nil
        precondition(fit(HStack(spacing: 0) { TupleView((none, red.frame(width: 1, height: 1))) })!.width == 1)
        precondition(fit(Optional(Text("ab")))!.width == 4)
        print("PASS stack items: spacers, dividers, ForEach, IDView targets, zIndex paint order and optional content")
    }
}
