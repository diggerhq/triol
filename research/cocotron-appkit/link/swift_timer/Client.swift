// SPDX-License-Identifier: Apache-2.0
import Foundation
import Combine
#if os(Linux)
import Ticks
#endif

public func cycle(_ loop: RunLoop, _ mode: RunLoop.Mode, _ body: @escaping (Date) -> Void) -> AnyCancellable {
    Timer.publish(every: 0.01, on: loop, in: mode).autoconnect().sink(receiveValue: body)
}

#if os(Linux)
final class Limited: Subscriber {
    typealias Failure = Never
    var token: Subscription?
    var dates = [Date]()
    func receive(subscription: Subscription) {
        token = subscription
        subscription.request(.max(1))
    }
    func receive(_ value: Date) -> Subscribers.Demand {
        dates.append(value)
        if dates.count == 2 { token?.cancel() }
        return .none
    }
    func receive(completion: Subscribers.Completion<Never>) { fatalError() }
}

let loop = RunLoop.main
let mode = RunLoop.Mode("timer-test")
func pump(_ mode: RunLoop.Mode = .default, until done: () -> Bool = { false }) {
    let end = Date(timeIntervalSinceNow: 0.1)
    repeat {
        if !loop.run(mode: mode, before: end) { break }
    } while !done() && Date() < end
}
let limited = Limited()
let publisher = Timer.publish(every: 0.01, tolerance: 0.001, on: loop, in: mode, options: .init())
precondition(publisher.runLoop === loop && publisher.mode == mode && publisher.options != nil)
precondition(publisher.interval == 0.01 && publisher.tolerance == 0.001)
publisher.subscribe(limited)
pump(mode)
precondition(limited.dates.isEmpty)
let start = Date()
let connection = publisher.connect()
pump()
precondition(limited.dates.isEmpty)
pump(mode)
precondition(limited.dates.count == 1 && limited.dates[0] >= start && limited.dates[0] <= Date())
connection.cancel()
connection.cancel()
limited.token?.request(.unlimited)
pump(mode)
precondition(limited.dates.count == 1, "disconnected timer fired")
let second = publisher.connect()
pump(mode)
precondition(limited.dates.count == 2 && limited.dates[1] > limited.dates[0])
second.cancel()

var dates = [Date]()
var sink: AnyCancellable? = cycle(loop, .common) { dates.append($0) }
pump(until: { dates.count >= 3 })
precondition(dates.count >= 3)
sink = nil
let stopped = dates.count
pump()
precondition(dates.count == stopped)
print("PASS connection, run loop mode, finite demand, disconnect, reconnect, reentrant cancel and autoconnect sink teardown")
#endif
