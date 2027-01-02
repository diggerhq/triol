// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI

private struct Leaf: View {
    var body: Never { fatalError("leaf") }
    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs { .init(.group([])) }
    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([.init(.group([])), .init(.group([]))])
    }
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 2 }
}

private struct Size: Equatable {
    var width: Double
    var height: Double
}

@MainActor private final class Events {
    var started: [Int] = []
    var stopped: [Int] = []
    func enter(_ id: Int, _ signal: AsyncStream<Int>.Continuation) async {
        started.append(id)
        signal.yield(id)
        // A stream with no producer suspends until cancellation.
        let (stream, keepAlive) = AsyncStream<Void>.makeStream()
        for await _ in stream {}
        keepAlive.finish()
        precondition(Task.isCancelled)
        stopped.append(id)
    }
}

private func list<V: View>(_ content: V) {
    precondition(V._viewListCount(inputs: .init()) == 2)
    let output = V._makeViewList(view: .init(content), inputs: .init(.init(environment: .init())))
    precondition(output.items.count == 2)
}

@main struct Tests {
    @MainActor static func main() async {
        let events = Events()
        let (signal, send) = AsyncStream<Int>.makeStream()
        var input = signal.makeAsyncIterator()
        @MainActor func overlay(_ width: Double, _ marker: Int) -> some View {
            Leaf().task { await events.enter(0, send) }
                .task(id: Size(width: width, height: 24)) { await events.enter(marker, send) }
        }
        let session = ViewTaskSession()
        list(overlay(80, 9))
        guard case .group(let children) = session.mount(overlay(80, 1)).node,
              children.isEmpty else { fatalError("content lost") }
        let original = session.tasks
        precondition(original.count == 2)
        let a = await input.next(), b = await input.next()
        precondition(Set([a, b]) == [0, 1])
        _ = session.mount(overlay(80, 2))
        precondition(session.tasks == original && !original.contains { $0.isCancelled })
        _ = session.mount(overlay(81, 3))
        let changed = session.tasks
        precondition(changed[0] != original[0] && changed[1] == original[1])
        precondition(original[0].isCancelled, "old task still active")
        precondition(!original[1].isCancelled)
        await original[0].value
        let next = await input.next()
        precondition(next == 3 && events.stopped == [1])
        session.unmount()
        session.unmount()
        precondition(session.tasks.isEmpty && changed.allSatisfy { $0.isCancelled })
        for task in changed { await task.value }
        precondition(events.started.sorted() == [0, 1, 3] && events.stopped.sorted() == [0, 1, 3])

        let once = Leaf().task { @MainActor in events.started.append(4) }
        _ = session.mount(once)
        let completed = session.tasks
        await completed[0].value
        _ = session.mount(once)
        precondition(session.tasks == completed && events.started.last == 4)
        _ = session.mount(Leaf())
        precondition(session.tasks.isEmpty)
        _ = session.mount(once)
        await session.tasks[0].value
        precondition(events.started.suffix(2) == [4, 4])
        var owner: ViewTaskSession? = .init()
        _ = owner!.mount(Leaf().task { await events.enter(5, send) })
        let owned = owner!.tasks[0]
        let last = await input.next()
        precondition(last == 5)
        owner = nil
        precondition(owned.isCancelled)
        await owned.value
        precondition(events.stopped.last == 5)
        print("PASS content, list count, stable tasks, ID restart, cancellation, remount and owner teardown")
    }
}
