// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI

final class Reads { var count = 0 }
struct Wrapper<Child: View>: View {
    let child: Child
    let reads: Reads
    var body: Child {
        reads.count += 1
        return child
    }
}

// A separate client conformance whose single view groups its two list items.
struct Pair<A: View, B: View>: View {
    let first: A
    let second: B
    var body: Never { preconditionFailure("dispatch must use the pair witnesses") }

    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        let a = A._makeView(view: _GraphValue(view.value.first), inputs: inputs)
        let b = B._makeView(view: _GraphValue(view.value.second), inputs: inputs)
        return _ViewOutputs(.group([a.node, b.node]))
    }

    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        let a = A._makeViewList(view: _GraphValue(view.value.first), inputs: inputs)
        let b = B._makeViewList(view: _GraphValue(view.value.second), inputs: inputs)
        return _ViewListOutputs(a.items + b.items)
    }

    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        guard let a = A._viewListCount(inputs: inputs), let b = B._viewListCount(inputs: inputs)
        else { return nil }
        return a + b
    }
}

struct Lines: View {
    let lines: [String]
    var body: Text { Text(lines.joined(separator: "\n")) }
    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        _ViewListOutputs(view.value.lines.map {
            Text._makeView(view: _GraphValue(Text($0)), inputs: inputs.view)
        })
    }
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { nil }
}

func single<V: View>(_ value: V, _ inputs: _ViewInputs) -> _ViewOutputs.Node {
    V._makeView(view: _GraphValue(value), inputs: inputs).node
}
func list<V: View>(_ value: V, _ inputs: _ViewInputs) -> [_ViewOutputs.Node] {
    V._makeViewList(view: _GraphValue(value), inputs: _ViewListInputs(inputs)).items.map(\.node)
}
func count<V: View>(_ value: V, depth: Int = 64) -> Int? {
    V._viewListCount(inputs: _ViewListCountInputs(depth: depth))
}

let reads = Reads()
let text = Text("run").bold() + Text("42").monospacedDigit().foregroundColor(.red)
let pair = Pair(first: text, second: Color.primary.opacity(0.25))
let erased: any View = Wrapper(child: Wrapper(child: pair, reads: reads), reads: reads)
var env = EnvironmentValues()
env.font = .title
env.foregroundColor = .blue
env.colorScheme = .dark
let dark = _ViewInputs(environment: env)
env.colorScheme = .light
let light = _ViewInputs(environment: env)
precondition(count(erased) == 2 && reads.count == 0)
guard case .group(let nodes) = single(erased, dark), nodes.count == 2,
      case .text(let runs) = nodes[0], case .color(let color) = nodes[1]
else { fatalError("missing group") }
precondition(reads.count == 2 && runs.map(\.string) == ["run", "42"])
precondition(runs[0].font == .title.bold() && runs[0].foreground == .blue)
precondition(runs[1].tabularDigits && runs[1].foreground == .red)
precondition(color.red == 1 && color.opacity == 0.25)
let flat = list(erased, light)
guard flat.count == 2, case .text(let words) = flat[0], case .color(let black) = flat[1]
else { fatalError("list order") }
precondition(words.count == 2 && black.red == 0 && reads.count == 4)
let dynamic = Wrapper(child: Lines(lines: ["a", "b", "c"]), reads: reads)
precondition(count(dynamic) == nil && list(dynamic, light).count == 3)
precondition(list(Lines(lines: []), dark).isEmpty)
let nested = Pair(first: pair, second: dynamic)
precondition(count(nested) == nil && list(nested, dark).count == 5)
let shallow = _ViewInputs(environment: env, depth: 1)
guard case .failure(.depthLimit) = single(erased, shallow),
      case .failure(.depthLimit) = list(erased, shallow).first else { fatalError("depth") }
precondition(count(erased, depth: 1) == nil)
let invalid: LocalizedStringKey = "bad \(1, specifier: "%q")"
guard case .failure(.invalidText) = single(Text(invalid), dark) else { fatalError("format") }
precondition(Never._viewListCount(inputs: _ViewListCountInputs()) == 0)
print("PASS nested bodies, styled runs, scheme snapshots, grouped and dynamic lists, count and failures")
