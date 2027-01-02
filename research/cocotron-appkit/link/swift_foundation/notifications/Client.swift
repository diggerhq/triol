// SPDX-License-Identifier: Apache-2.0
import Foundation
import Combine
import Notices


final class Receiver: Subscriber {
    typealias Input = Notices.Notification
    typealias Failure = Never
    var token: Subscription?
    var values = [Int]()
    var onValue: (() -> Void)?
    func receive(subscription: Subscription) { token = subscription }
    func receive(_ value: Input) -> Subscribers.Demand {
        values.append(value.userInfo?["number"] as! Int)
        onValue?()
        return .none
    }
    func receive(completion: Subscribers.Completion<Never>) { fatalError("unexpected completion") }
}

let center = NotificationCenter()
let focus = Notification.Name("focus")
let sender = NSObject()
let other = NSObject()
let input = Notices.Notification(name: focus, object: sender, userInfo: ["number": 10])
precondition(input.object as? NSObject === sender && input.userInfo?["number"] as? Int == 10)
let raw = NSNotification(name: focus, object: sender, userInfo: ["number": 25])
let bridged = Notices.Notification._unconditionallyBridgeFromObjectiveC(raw)
precondition(bridged.object as? NSObject === sender && bridged.userInfo?["number"] as? Int == 25)
let publisher = center.publisher(for: focus, object: sender)
let receiver = Receiver()
publisher.subscribe(receiver)
// Retain the real center token past cancellation so its deinit cannot mask
// a missing removeObserver call in the instrumented registration check.
let registration = Mirror(reflecting: receiver.token!).descendant("token", "some") as AnyObject?
precondition(registration != nil)
func post(_ n: Int) { center.post(name: focus, object: sender, userInfo: ["number": n]) }
post(1)
precondition(receiver.values.isEmpty)
receiver.token!.request(.max(1))
center.post(name: focus, object: other)
center.post(name: .init("wrong"), object: sender)
post(2)
post(3)
precondition(receiver.values == [2])
receiver.token!.request(.unlimited)
receiver.onValue = { receiver.token!.cancel() }
post(4)
receiver.token!.cancel()
post(5)
precondition(receiver.values == [2, 4])
withExtendedLifetime(registration) { post(6) }

var count = 0
var sink: AnyCancellable? = center.publisher(for: focus).sink { note in
    precondition(note.name == focus && note.object as? NSObject === other)
    count += 1
}
center.post(name: focus, object: other)
precondition(count == 1)
sink = nil
center.post(name: focus, object: other)
precondition(count == 1)
print("PASS notification bridge, filters, finite demand, synchronous cancellation and removal")
