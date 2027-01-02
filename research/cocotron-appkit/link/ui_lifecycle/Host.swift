// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import Combine

private struct Leaf: View {
    var body: Never { fatalError("leaf") }
    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        .init(.group([]))
    }
    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

private func count<V: View>(_ value: V) -> Int? { V._viewListCount(inputs: .init()) }
private func snapshot<V: View>(_ value: V) -> _ViewOutputs {
    V._makeView(view: .init(value), inputs: .init(environment: .init()))
}

@main struct LifecycleTests {
    static func main() {
        let session = LifecycleSession()
        var events: [String] = []
        func item(_ tag: String, _ value: Int?) -> some View {
            Leaf().onAppear { events.append("+\(tag)") }
                .onDisappear { events.append("-\(tag)") }
                .onChange(of: value) { events.append("\(tag)=\($0.map(String.init) ?? "nil")") }
        }
        let first = item("a", 1)
        precondition(count(first) == 1)
        _ = snapshot(first)
        precondition(events.isEmpty)
        guard case .group(let nodes) = session.redraw(first).node, nodes.isEmpty else { fatalError() }
        _ = session.redraw(item("b", 1))
        _ = session.redraw(item("b", nil))
        _ = session.redraw(item("b", nil))
        _ = session.redraw(item("c", 3))
        session.unmount()
        session.unmount()
        precondition(events == ["+a", "b=nil", "c=3", "-c"])

        events = []
        func rows(_ ids: [Int]) -> some View {
            ForEach(ids, id: \.self) { id in item(String(id), id) }
        }
        precondition(session.list(rows([1,2])).items.count == 2)
        _ = session.list(rows([2,1]))
        _ = session.list(rows([1,3]))
        precondition(events == ["+1", "+2", "-2", "+3"])
        session.unmount()
        precondition(events.suffix(2) == ["-1", "-3"])

        events = []
        func branch(_ yes: Bool) -> some View {
            _ConditionalContent(yes, then: { item("yes", 1) }, else: { item("no", 2) })
        }
        _ = session.redraw(TupleView((branch(true), item("peer", 0))))
        _ = session.redraw(TupleView((branch(false), item("peer", 1))))
        precondition(events == ["+yes", "+peer", "-yes", "+no", "peer=1"])
        session.unmount()
        events = []
        _ = session.redraw(IDView(item("one", 1), id: 1))
        _ = session.redraw(IDView(item("two", 1), id: 2))
        precondition(events == ["+one", "-one", "+two"])
        session.unmount()

        events = []
        let a = CurrentValueSubject<Int, Never>(5)
        let b = CurrentValueSubject<Int, Never>(9)
        func listener(_ source: CurrentValueSubject<Int, Never>, _ label: String) -> some View {
            Leaf().onReceive(source) { events.append("\(label):\($0)") }
        }
        let listening = listener(a, "first")
        _ = snapshot(listening)
        precondition(count(listening) == 1 && events.isEmpty)
        precondition(session.list(listening).items.count == 1)
        _ = session.list(listener(a, "latest"))
        a.send(7)
        _ = session.list(listener(b, "new"))
        a.send(8)
        b.send(10)
        b.send(completion: .finished)
        b.send(11)
        session.unmount()
        precondition(events == ["first:5", "latest:7", "new:9", "new:10"])

        let stream = PassthroughSubject<Int, Never>()
        var subscriptions = 0, cancellations = 0
        let tracked = stream.handleEvents(receiveSubscription: { _ in subscriptions += 1 },
                                          receiveCancel: { cancellations += 1 })
        events = []
        _ = session.redraw(Leaf().onReceive(tracked) { events.append(String($0)) })
        stream.send(1)
        session.unmount()
        stream.send(2)
        precondition(subscriptions == 1 && cancellations == 1 && events == ["1"])

        // A disappearance handler may publish while the tree is torn down.
        events = []
        _ = session.redraw(Leaf().onDisappear { stream.send(42) }
            .onReceive(stream) { events.append(String($0)) })
        session.unmount()
        precondition(events.isEmpty)

        // A synchronous initial value can trigger UI teardown before sink returns.
        events = []
        _ = session.redraw(Leaf().onReceive(a) { value in
            events.append(String(value))
            session.unmount()
        })
        a.send(99)
        precondition(events == ["8"])
        events = []
        do {
            let isolated = LifecycleSession()
            _ = isolated.redraw(item("host", 0).onReceive(stream) { _ in events.append("received") })
            stream.send(3)
            withExtendedLifetime(isolated) {}
        }
        stream.send(4)
        precondition(events == ["+host", "received", "-host"])
        print("PASS appearance, change, identity, forwarding, subscription replacement, completion and teardown")
    }
}
