// cancel-probe: U13's negative control. A strict subscriber counts every value
// that reaches it after it cancelled. `cancel-probe real` drives the framework's
// own publishers and must report zero; `cancel-probe rogue` drives a test-only
// publisher that ignores cancel and must be caught (exit 1). check.sh also
// rebuilds `real` against a mutated OpenCombine whose PassthroughSubject keeps
// the subscriber after cancel, which must be caught too. Original Tirol code.
import Foundation
import Dispatch
import ProbeShim

var violations = 0

final class Strict<Input, Failure: Error>: Subscriber {
    let name: String
    var subscription: Subscription?
    var cancelled = false
    var before = 0
    let lock = NSLock()
    let initial: Subscribers.Demand
    init(_ name: String, demand: Subscribers.Demand = .unlimited) { self.name = name; self.initial = demand }
    func receive(subscription: Subscription) {
        self.subscription = subscription
        subscription.request(initial)
    }
    func receive(_ input: Input) -> Subscribers.Demand {
        lock.lock(); defer { lock.unlock() }
        if cancelled {
            violations += 1
            print("VALUE_AFTER_CANCEL \(name) \(input)")
        } else {
            before += 1
        }
        return .none
    }
    func receive(completion: Subscribers.Completion<Failure>) {}
    func cancel() {
        lock.lock(); cancelled = true; lock.unlock()
        subscription?.cancel()
    }
}

func report(_ s: Strict<some Any, some Error>) {
    print("case \(s.name) before_cancel \(s.before)")
}

func real() {
    let p = PassthroughSubject<Int, Never>()
    let a = Strict<Int, Never>("passthrough")
    p.subscribe(a); p.send(1); a.cancel(); p.send(2); p.send(3); report(a)

    let c = CurrentValueSubject<Int, Never>(0)
    let b = Strict<Int, Never>("current_value")
    c.subscribe(b); c.send(1); b.cancel(); c.send(2); c.value = 3; report(b)

    let q = PassthroughSubject<Int, Never>()
    let d = Strict<Int, Never>("operator_chain")
    q.map { $0 * 2 }.filter { _ in true }.scan(0, +).removeDuplicates().subscribe(d)
    q.send(1); d.cancel(); q.send(2); report(d)

    let m1 = PassthroughSubject<Int, Never>(), m2 = PassthroughSubject<Int, Never>()
    let e = Strict<Int, Never>("merge")
    m1.merge(with: m2).subscribe(e); m1.send(1); e.cancel(); m1.send(2); m2.send(3); report(e)

    let s = PassthroughSubject<Int, Never>()
    let shared = s.share()
    let f = Strict<Int, Never>("share"), g = Strict<Int, Never>("share_other")
    shared.subscribe(f); shared.subscribe(g); s.send(1); f.cancel(); s.send(2); report(f); report(g)

    let h = Strict<Int, Never>("sequence_demand", demand: .max(1))
    (1...5).publisher.subscribe(h); h.cancel(); h.subscription?.request(.max(3)); report(h)

    var sinkAfter = 0, sinkCancelled = false
    let sp = PassthroughSubject<Int, Never>()
    let token = sp.sink { _ in if sinkCancelled { sinkAfter += 1 } }
    sp.send(1); token.cancel(); sinkCancelled = true; sp.send(2)
    if sinkAfter > 0 { violations += sinkAfter; print("VALUE_AFTER_CANCEL sink \(sinkAfter)") }
    print("case sink after_cancel \(sinkAfter)")

    let queue = DispatchQueue(label: "tirol.u13.cancel")
    let qp = PassthroughSubject<Int, Never>()
    let k = Strict<Int, Never>("receive_on_queue")
    qp.receive(on: probeScheduler(queue)).subscribe(k)
    qp.send(1); queue.sync {}; k.cancel(); qp.send(2); queue.sync {}; report(k)
}

// Test-only fake (test configuration, never shipped): a publisher whose
// subscription ignores cancel and keeps delivering.
struct Rogue: Publisher {
    typealias Output = Int
    typealias Failure = Never
    final class Sub<S: Subscriber>: Subscription where S.Input == Int, S.Failure == Never {
        let downstream: S
        init(_ d: S) { downstream = d }
        func request(_ demand: Subscribers.Demand) {}
        func cancel() {} // the bug under test
        func push(_ n: Int) { _ = downstream.receive(n) }
    }
    let onSubscribe: (Sub<Strict<Int, Never>>) -> Void
    func receive<S: Subscriber>(subscriber: S) where S.Input == Int, S.Failure == Never {
        let sub = Sub(subscriber)
        subscriber.receive(subscription: sub)
        if let strict = sub as? Sub<Strict<Int, Never>> { onSubscribe(strict) }
    }
}

func rogue() {
    var held: Rogue.Sub<Strict<Int, Never>>?
    let r = Strict<Int, Never>("rogue")
    Rogue { held = $0 }.subscribe(r)
    held?.push(1); r.cancel(); held?.push(2); report(r)
}

let mode = CommandLine.arguments.dropFirst().first ?? "real"
print("impl \(probeCombineImpl) mode \(mode)")
switch mode {
case "real": real()
case "rogue": rogue()
default: print("usage: cancel-probe real|rogue"); exit(2)
}
print("violations \(violations)")
exit(violations == 0 ? 0 : 1)
