// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics

struct Badge: ViewModifier {
    func body(content: Content) -> some View { content.padding(.horizontal, 2).offset(y: 3) }
}

func output<V: View>(_ value: V) -> _ViewOutputs.Node {
    V._makeView(view: _GraphValue(value), inputs: _ViewInputs(environment: EnvironmentValues())).node
}
func count<V: View>(_ value: V) -> Int? { V._viewListCount(inputs: .init()) }
func measure(_ runs: [Text.Run], _ width: Double?, _ height: Double?) -> (Double, Double)? {
    let length = runs.reduce(0) { $0 + $1.string.count }
    return (Double(length) * 5, 10)
}
func fit<V: View>(_ value: V) -> LayoutResult {
    LayoutResult.fit(output(value), text: measure)!
}
func check(_ result: LayoutResult, _ w: Double, _ h: Double, _ xy: [[Double]]) {
    precondition(result.width == w && result.height == h)
    precondition(result.leaves.map { [$0.x, $0.y] } == xy)
}

let label = Text("A") + Text("B").bold()
check(fit(label.modifier(Badge())), 14, 10, [[2,3]])
check(fit(label.frame(width: 30, height: 20, alignment: .bottomTrailing).padding(4).offset(x: -1, y: 2)),
      38, 28, [[23,16]])
check(fit(label.padding(4).frame(width: 30, height: 20, alignment: .bottomTrailing)),
      30, 20, [[16,6]])
check(fit(label.padding(.leading, -2)), 8, 10, [[-2,0]])
check(fit(Color.red.padding(.horizontal, 3).frame(width: 20, height: 12)), 20, 12, [[3,0]])
let flexible = _FlexFrameLayout(minWidth: 12, idealWidth: 22, maxWidth: 30,
                                 minHeight: 6, idealHeight: nil, maxHeight: 12, alignment: .center)
check(fit(label.modifier(flexible)), 22, 10, [[6,0]])
check(LayoutResult.fit(output(label.modifier(flexible)), width: 100, height: 8, text: measure)!,
      30, 8, [[10,-1]])
let row = HStack(alignment: .bottom, spacing: 4) {
    TupleView((label.offset(x: 3), EmptyView(), Color.red.frame(width: 8, height: 14)))
}
check(fit(row), 22, 14, [[3,4],[14,0]])
let column = VStack(alignment: .trailing, spacing: 1) { TupleView((row, label)) }
check(fit(column), 22, 25, [[3,4],[14,0],[12,15]])
check(fit(ZStack(alignment: .bottom) { TupleView((column, label)) }), 22, 25, [[3,4],[14,0],[12,15],[6,15]])
check(fit(HStack { EmptyView() }), 0, 0, [])
precondition(count(row) == 1 && count(TupleView((label, label)).padding()) == 2)
precondition(LayoutResult.fit(output(label.frame(width: -1)), text: measure) == nil)
precondition(LayoutResult.fit(output(label.offset(y: .nan)), text: measure) == nil)
precondition(LayoutResult.fit(output(row), text: { _,_,_ in nil }) == nil)
precondition(MemoryLayout<_FrameLayout>.size == 48)
precondition(MemoryLayout<_FlexFrameLayout>.size == 112)
precondition(MemoryLayout<_OffsetEffect>.size == 16)
precondition(MemoryLayout<ModifiedContent<Text, _FrameLayout>>.size == 80)
precondition(Edge.Set(.leading).rawValue == 2 && Edge.Set.all.rawValue == 15)
precondition(UnitPoint.bottomTrailing.x == 1 && UnitPoint.topLeading.y == 0)
let constrained = label.padding(.horizontal, 7).frame(width: 6, height: 12)
let squeezed = LayoutResult.fit(output(constrained)) { runs, width, height in
    precondition(width == 0 && height == 12 && runs.map(\.string).joined() == "AB")
    return (0, 10)
}
check(squeezed!, 6, 12, [[3,1]])
let items = TupleView((label, EmptyView(), label)).padding(1)
let list = type(of: items)._makeViewList(view: _GraphValue(items),
                                        inputs: .init(.init(environment: .init())))
precondition(list.items.count == 2)
for item in list.items { check(LayoutResult.fit(item.node, text: measure)!, 12, 12, [[1,1]]) }
print("PASS nested modifier dispatch, proposals, placement, stacks and failure controls")
