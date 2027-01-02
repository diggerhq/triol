// combine-probe: a deterministic trace of publishers, subjects, operators and
// schedulers. Every line is "<case> <event>". The same source builds against
// Apple's Combine on a Mac (the reference) and against OpenCombine here; U13's
// positive case is that both traces match byte for byte. Original Tirol code.
import Foundation
import Dispatch
import ProbeShim

var bag = Set<AnyCancellable>()

func trace<P: Publisher>(_ name: String, _ p: P) {
    p.sink(receiveCompletion: { c in
        switch c {
        case .finished: print("\(name) finished")
        case .failure(let e): print("\(name) failure \(e)")
        }
    }, receiveValue: { v in print("\(name) value \(v)") }).store(in: &bag)
}

enum ProbeError: Error, CustomStringConvertible {
    case odd(Int)
    var description: String {
        switch self { case .odd(let n): return "odd(\(n))" }
    }
}

// Publishers
trace("just", Just(7))
trace("sequence", [1, 2, 3].publisher)
trace("empty", Empty<Int, Never>())
trace("fail", Fail<Int, ProbeError>(error: .odd(1)))
trace("future", Future<Int, Never> { promise in promise(.success(42)) })
trace("deferred", Deferred { Just("lazy") })
trace("record", Record<Int, Never>(output: [4, 5], completion: .finished))

// Subjects
let passthrough = PassthroughSubject<Int, Never>()
passthrough.send(0) // no subscriber yet: dropped
trace("passthrough", passthrough)
passthrough.send(1)
passthrough.send(2)
passthrough.send(completion: .finished)
passthrough.send(3) // after completion: dropped

let current = CurrentValueSubject<String, Never>("a")
trace("current", current)
current.value = "b"
current.send("c")
print("current read \(current.value)")
current.send(completion: .finished)

// Operators
trace("map_filter", (1...6).publisher.map { $0 * 10 }.filter { $0 % 20 == 0 })
trace("compact_map", ["1", "x", "3"].publisher.compactMap { Int($0) })
trace("scan", [1, 2, 3, 4].publisher.scan(0, +))
trace("reduce", [1, 2, 3, 4].publisher.reduce(0, +))
trace("remove_duplicates", [1, 1, 2, 2, 2, 3, 1].publisher.removeDuplicates())
trace("collect2", (1...5).publisher.collect(2))
trace("collect_all", (1...3).publisher.collect())
trace("first_last", [4, 5, 6].publisher.first().append([4, 5, 6].publisher.last()))
trace("drop_prefix", (1...10).publisher.dropFirst(2).prefix(3))
trace("prepend_append", Just(5).prepend(1, 2).append(9))
trace("flat_map", [1, 2].publisher.flatMap { n in [n, n * 100].publisher })
trace("merge", [1, 3].publisher.merge(with: [2, 4].publisher))
trace("zip", [1, 2, 3].publisher.zip(["a", "b"].publisher).map { "\($0.0)\($0.1)" })
let left = PassthroughSubject<Int, Never>(), right = PassthroughSubject<String, Never>()
trace("combine_latest", left.combineLatest(right).map { "\($0.0)\($0.1)" })
left.send(1); right.send("x"); left.send(2); right.send("y")
left.send(completion: .finished); right.send(completion: .finished)
trace("try_map", [2, 4, 5, 6].publisher.tryMap { n -> Int in
    if n % 2 == 1 { throw ProbeError.odd(n) }
    return n / 2
})
trace("catch", Fail<Int, ProbeError>(error: .odd(3)).catch { _ in Just(-1) })
trace("replace_error", Fail<Int, ProbeError>(error: .odd(3)).replaceError(with: 0))
trace("map_error", Fail<Int, ProbeError>(error: .odd(9)).mapError { e in ProbeError.odd(("\(e)".count)) })
trace("set_failure", Just(1).setFailureType(to: ProbeError.self))
trace("replace_nil", [1, nil, 3].publisher.replaceNil(with: 0))
trace("contains", (1...5).publisher.contains(3))
trace("all_satisfy", (1...5).publisher.allSatisfy { $0 > 0 })
trace("count", (1...5).publisher.count())
trace("min_max", [3, 1, 2].publisher.min().append([3, 1, 2].publisher.max()))
trace("output_at", (10...20).publisher.output(at: 3))
trace("ignore_output", (1...3).publisher.ignoreOutput())
trace("eraseToAny", Just(1).map { $0 + 1 }.eraseToAnyPublisher())

var attempts = 0
trace("retry", Deferred { () -> AnyPublisher<Int, ProbeError> in
    attempts += 1
    return attempts < 3 ? Fail(error: ProbeError.odd(attempts)).eraseToAnyPublisher()
                        : Just(attempts).setFailureType(to: ProbeError.self).eraseToAnyPublisher()
}.retry(5))

let shared = PassthroughSubject<Int, Never>()
let sharedPub = shared.map { $0 * 2 }.share()
// Fan-out order across subscribers is unspecified (OpenCombine keeps them in a
// Set), so each subscriber's events are collected and printed in a fixed order.
var shareLog: [String: [String]] = [:]
for name in ["share_a", "share_b"] {
    sharedPub.sink(receiveCompletion: { _ in shareLog[name, default: []].append("finished") },
                   receiveValue: { shareLog[name, default: []].append("value \($0)") }).store(in: &bag)
}
shared.send(21)
shared.send(completion: .finished)
for name in ["share_a", "share_b"] { for e in shareLog[name] ?? [] { print("\(name) \(e)") } }

// Demand: a subscriber that asks for two values only.
final class TwoOnly: Subscriber {
    typealias Input = Int
    typealias Failure = Never
    func receive(subscription: Subscription) { subscription.request(.max(2)) }
    func receive(_ input: Int) -> Subscribers.Demand { print("demand value \(input)"); return .none }
    func receive(completion: Subscribers.Completion<Never>) { print("demand finished") }
}
(1...5).publisher.subscribe(TwoOnly())

// Cancel: nothing arrives after cancel.
let cancelSubject = PassthroughSubject<Int, Never>()
let token = cancelSubject.sink { print("cancel value \($0)") }
cancelSubject.send(1)
token.cancel()
cancelSubject.send(2)
print("cancel done")

// Assign
final class Box { var n = 0 }
let box = Box()
[1, 2, 3].publisher.assign(to: \.n, on: box).store(in: &bag)
print("assign \(box.n)")

// Schedulers
trace("immediate", Just(1).receive(on: ImmediateScheduler.shared).subscribe(on: ImmediateScheduler.shared))
let queue = DispatchQueue(label: "tirol.u13.probe")
let done = DispatchSemaphore(value: 0)
(1...3).publisher
    .subscribe(on: probeScheduler(queue))
    .receive(on: probeScheduler(queue))
    .map { $0 * 3 }
    .sink(receiveCompletion: { _ in print("queue finished"); done.signal() },
          receiveValue: { print("queue value \($0)") })
    .store(in: &bag)
done.wait()
let delayed = DispatchSemaphore(value: 0)
Just("late")
    .delay(for: .milliseconds(20), scheduler: probeScheduler(queue))
    .sink { print("delay value \($0)"); delayed.signal() }
    .store(in: &bag)
delayed.wait()
let debounced = DispatchSemaphore(value: 0)
let typing = PassthroughSubject<String, Never>()
typing
    .debounce(for: .milliseconds(50), scheduler: probeScheduler(queue))
    .sink { print("debounce value \($0)"); debounced.signal() }
    .store(in: &bag)
queue.sync { typing.send("h"); typing.send("he"); typing.send("hey") }
debounced.wait()
var fired = 0
let ticks = DispatchSemaphore(value: 0)
probeScheduler(queue).schedule(after: probeScheduler(queue).now.advanced(by: .milliseconds(5)),
                               interval: .milliseconds(5)) {
    fired += 1
    if fired == 3 { ticks.signal() }
}.store(in: &bag)
ticks.wait()
queue.sync { print("schedule_interval fired>=3 \(fired >= 3)") }

print("probe end")
