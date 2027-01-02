// SPDX-License-Identifier: Apache-2.0
import Combine
#if os(Linux)
import Foundation
public typealias NSNotificationCenter = Foundation.NotificationCenter
public typealias NSNotificationName = Foundation.Notification.Name
#else
import TirolNotificationInterop
#endif

public struct Notification {
    public let name: NSNotificationName
    public let object: Any?
    public let userInfo: [AnyHashable: Any]?

    public init(name: NSNotificationName, object: Any? = nil, userInfo: [AnyHashable: Any]? = nil) {
        self.name = name
        self.object = object
        self.userInfo = userInfo
    }

    public static func _unconditionallyBridgeFromObjectiveC(_ source: NSNotification?) -> Self {
        guard let source else { preconditionFailure("Missing NSNotification") }
        #if os(Linux)
        let info = source.userInfo
        #else
        let info = source.userInfo.map { dictionary in
            var values = [AnyHashable: Any]()
            let keys = TirolKeys(dictionary)
            while let key = TirolNextKey(keys) {
                if let text = TirolKeyText(key), let value = TirolValue(dictionary, key) {
                    values[String(cString: text)] = value
                }
            }
            return values
        }
        #endif
        return Self(name: source.name, object: source.object, userInfo: info)
    }
}

extension NSNotificationCenter {
    public struct Publisher: Combine.Publisher {
        public typealias Output = Notification
        public typealias Failure = Never
        public let center: NSNotificationCenter
        public let name: NSNotificationName
        public let object: AnyObject?

        public func receive<S: Subscriber>(subscriber: S) where S.Input == Output, S.Failure == Never {
            let subscription = Observation(center: center, downstream: subscriber)
            subscription.start(name, object)
            subscriber.receive(subscription: subscription)
        }
    }

    public func publisher(for name: NSNotificationName, object: AnyObject? = nil) -> Publisher {
        Publisher(center: self, name: name, object: object)
    }
}

private final class Observation<S: Subscriber>: Subscription, @unchecked Sendable
where S.Input == Notification, S.Failure == Never {
    let center: NSNotificationCenter
    let lock = NSRecursiveLock()
    private var downstream: S?
    private var demand: Subscribers.Demand = .none
    #if os(Linux)
    private var token: NSObjectProtocol?
    #else
    private var token: NSObject?
    #endif

    init(center: NSNotificationCenter, downstream: S) {
        self.center = center
        self.downstream = downstream
    }

    func start(_ name: NSNotificationName, _ object: AnyObject?) {
        #if os(Linux)
        token = center.addObserver(forName: name, object: object, queue: nil) { [weak self] note in
            self?.deliver(note as NSNotification)
        }
        #else
        // The pointer is borrowed only during synchronous registration.
        token = withExtendedLifetime(object) {
            let sender = object.map { UnsafeRawPointer(Unmanaged.passUnretained($0).toOpaque()) }
            return TirolObserve(center, name, sender) { [weak self] note in
                self?.deliver(note)
            }
        }
        #endif
    }

    func request(_ more: Subscribers.Demand) {
        lock.lock()
        defer { lock.unlock() }
        demand += more
    }

    private func deliver(_ note: NSNotification) {
        // Synchronous posting allows cancellation and nested posts from receive.
        lock.lock()
        defer { lock.unlock() }
        guard let downstream, demand > .none else { return }
        demand -= 1
        let additional = downstream.receive(._unconditionallyBridgeFromObjectiveC(note))
        demand += additional
    }

    func cancel() {
        lock.lock()
        let old = token
        token = nil
        downstream = nil
        lock.unlock()
        if let old { center.removeObserver(old) }
    }

    deinit { cancel() }
}
