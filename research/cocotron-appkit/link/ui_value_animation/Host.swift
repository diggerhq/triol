// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import TirolRuntimeLog

private final class Trace {
    var samples: [Animation?] = []
}

private struct Sample: View {
    let trace: Trace
    var body: Text {
        trace.samples.append(Transaction.current.animation)
        return Text("sample")
    }
}

private struct LastFirst: _VariadicView_ViewRoot {
    func body(children: _VariadicView_Children) -> some View {
        precondition(children.count == 2)
        return TupleView((children[1], children[0]))
    }
}

private func list<V: View>(_ value: V, _ env: EnvironmentValues) -> [_ViewOutputs] {
    V._makeViewList(view: _GraphValue(value), inputs: _ViewListInputs(.init(environment: env))).items
}

private func single<V: View>(_ value: V, _ env: EnvironmentValues, depth: Int = 64) -> _ViewOutputs.Node {
    V._makeView(view: _GraphValue(value), inputs: .init(environment: env, depth: depth)).node
}

private func string(_ node: _ViewOutputs.Node) -> String {
    guard case .text(let runs) = node else { preconditionFailure() }
    return runs.map(\.string).joined()
}

@main enum Test {
    static func main() {
        let env = EnvironmentValues()
        let session = ValueAnimationSession()
        let curve = Animation.linear(duration: 2)
        let outer = Animation.easeOut(duration: 1)
        let trace = Trace()
        func pass(_ value: Int?, _ animation: Animation?, listMode: Bool = false) {
            session.update(in: env) { snapshot in
                let view = Sample(trace: trace).animation(animation, value: value)
                if listMode {
                    precondition(list(view, snapshot).count == 1)
                } else {
                    precondition(string(single(view, snapshot)) == "sample")
                }
            }
        }
        withAnimation(outer) {
            pass(nil, curve)
            pass(nil, curve)
            pass(1, curve)
            pass(1, curve)
            pass(2, nil)
            var disabled = Transaction.current
            disabled.disablesAnimations = true
            withTransaction(disabled) { pass(3, curve) }
            pass(3, curve)
            pass(nil, curve, listMode: true)
            precondition(Transaction.current.animation == outer)
        }
        precondition(trace.samples == [outer, outer, curve, outer, nil, outer, outer, curve])
        precondition(Transaction.current.animation == nil)
        session.update(in: env) { _ in }
        pass(4, curve)
        precondition(trace.samples.last! == nil)

        let second = ValueAnimationSession()
        func siblings(_ left: Int, _ right: Int) {
            second.update(in: env) { snapshot in
                let pair = TupleView((Sample(trace: trace).animation(curve, value: left),
                                      Sample(trace: trace).animation(outer, value: right)))
                precondition(list(pair, snapshot).count == 2)
            }
        }
        siblings(1, 2)
        siblings(2, 2)
        siblings(2, 3)
        precondition(Array(trace.samples.suffix(6)) == [nil, nil, curve, nil, nil, outer])

        var built = 0
        let tree = _VariadicView.Tree(LastFirst()) {
            built += 1
            return TupleView((Text("first"), EmptyView(), Text("last")))
        }
        precondition(list(tree, env).map { string($0.node) } == ["last", "first"])
        guard case .group(let nodes) = single(tree, env) else { preconditionFailure() }
        precondition(nodes.map(string) == ["last", "first"] && built == 1)
        guard case .failure(.depthLimit) = single(tree, env, depth: 0) else { preconditionFailure() }

        let log = Log.runtimeIssuesLog
        precondition(log == Log.runtimeIssuesLog)
        emitLiteral(#dsohandle, log, os_log_type_t(rawValue: 16), "invalid update")
        print("PASS transaction scope, tree snapshots and runtime log identity")
    }
}
