// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI

final class Reads { var count = 0 }
struct Tracked: View {
    let reads: Reads
    let name: String
    var body: Text {
        reads.count += 1
        return Text(name).bold()
    }
}

func count<V: View>(_ value: V) -> Int? {
    V._viewListCount(inputs: _ViewListCountInputs())
}

func single<V: View>(_ value: V, _ inputs: _ViewInputs) -> _ViewOutputs.Node {
    V._makeView(view: _GraphValue(value), inputs: inputs).node
}

func list<V: View>(_ value: V, _ inputs: _ViewInputs) -> [_ViewOutputs.Node] {
    V._makeViewList(view: _GraphValue(value), inputs: _ViewListInputs(inputs)).items.map(\.node)
}

let reads = Reads()
var environment = EnvironmentValues()
environment.font = .title
environment.colorScheme = .dark
let inputs = _ViewInputs(environment: environment)
let tracked = Tracked(reads: reads, name: "first")
let content = Group {
    TupleView((label: tracked, spacer: EmptyView(),
               nested: Group { TupleView((Color.primary, Text("last").monospacedDigit())) }))
}
precondition(count(content) == 3 && reads.count == 0)
let flat = list(content, inputs)
guard flat.count == 3, case .text(let first) = flat[0],
      case .color(let color) = flat[1], case .text(let last) = flat[2]
else { fatalError("wrong flattened order") }
precondition(first[0].string == "first" && first[0].font == .title.bold())
precondition(color.red == 1 && last[0].string == "last" && last[0].tabularDigits)
precondition(reads.count == 1)
let erased = AnyView(AnyView(content))
precondition(count(erased) == nil && list(erased, inputs).count == 3)
guard case .group(let items) = single(erased, inputs), items.count == 3,
      case .group(let empty) = items[1], empty.isEmpty,
      case .group(let inner) = items[2], inner.count == 2 else { fatalError("lost structure") }
precondition(reads.count == 3)
let none = TupleView((EmptyView(), Group { EmptyView() }, TupleView(())))
precondition(count(none) == 0 && list(none, inputs).isEmpty)
precondition(list(AnyView(EmptyView()), inputs).isEmpty)
let mixed = TupleView((EmptyView(), erased, Color.red))
precondition(count(mixed) == nil && list(mixed, inputs).count == 4)

var builds: [String] = []
let yes = _ConditionalContent(true, then: { builds.append("yes"); return tracked },
                              else: { builds.append("wrong"); return Color.red })
let no = _ConditionalContent(false, then: { builds.append("wrong"); return tracked },
                             else: { builds.append("no"); return Color.red })
precondition(builds == ["yes", "no"] && count(yes) == 1 && count(no) == 1)
let before = reads.count
guard case .color(let red) = single(no, inputs), red.green == 0,
      case .text(let label) = list(yes, inputs).first, label[0].string == "first"
else { fatalError("wrong branch") }
precondition(reads.count == before + 1)
let unequal = _ConditionalContent(false, then: { content }, else: { EmptyView() })
precondition(count(unequal) == nil && list(unequal, inputs).isEmpty)
let unknown = _ConditionalContent(true, then: { erased }, else: { AnyView(Color.blue) })
precondition(count(unknown) == nil && list(unknown, inputs).count == 3)
print("PASS branch construction, heterogeneous order, nested structure, erasure and counts")
