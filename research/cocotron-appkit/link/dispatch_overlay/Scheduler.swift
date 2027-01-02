// SPDX-License-Identifier: Apache-2.0
import Combine
import DispatchABI

extension DispatchQueue: @retroactive Scheduler {
    public struct SchedulerTimeType: Strideable {
        public let dispatchTime: DispatchTime
        public init(_ time: DispatchTime) { dispatchTime = time }
        public func distance(to other: Self) -> Stride {
            .nanoseconds(Int(tirolDistance(dispatchTime.rawValue, other.dispatchTime.rawValue)))
        }
        public func advanced(by n: Stride) -> Self {
            Self(dispatchTime + .nanoseconds(n.nanoseconds))
        }
        public struct Stride: SignedNumeric, Comparable, SchedulerTimeIntervalConvertible {
            public let nanoseconds: Int
            public var magnitude: UInt { nanoseconds.magnitude }
            public init(integerLiteral value: Int) { self = .seconds(value) }
            public init?<T: BinaryInteger>(exactly source: T) {
                guard let n = Int(exactly: source) else { return nil }
                let (v, overflow) = n.multipliedReportingOverflow(by: 1_000_000_000)
                guard !overflow else { return nil }
                nanoseconds = v
            }
            private init(_ value: Int) { nanoseconds = value }
            public static func seconds(_ s: Int) -> Self { Self(Int(DispatchTimeInterval.seconds(s).nanos)) }
            public static func seconds(_ s: Double) -> Self { Self(nanos(s)) }
            public static func milliseconds(_ ms: Int) -> Self { Self(Int(DispatchTimeInterval.milliseconds(ms).nanos)) }
            public static func microseconds(_ us: Int) -> Self { Self(Int(DispatchTimeInterval.microseconds(us).nanos)) }
            public static func nanoseconds(_ ns: Int) -> Self { Self(ns) }
            public static func + (a: Self, b: Self) -> Self { Self(a.nanoseconds + b.nanoseconds) }
            public static func - (a: Self, b: Self) -> Self { Self(a.nanoseconds - b.nanoseconds) }
            public static func * (a: Self, b: Self) -> Self {
                let product = a.nanoseconds.multipliedFullWidth(by: b.nanoseconds)
                return Self(Int(1_000_000_000).dividingFullWidth(product).quotient)
            }
            public static func *= (a: inout Self, b: Self) { a = a * b }
            public static func < (a: Self, b: Self) -> Bool { a.nanoseconds < b.nanoseconds }
        }
    }

    public struct SchedulerOptions {
        public let qos: DispatchQoS
        public let flags: DispatchWorkItemFlags
        public let group: DispatchGroup?
        public init(qos: DispatchQoS = .unspecified, flags: DispatchWorkItemFlags = [], group: DispatchGroup? = nil) {
            self.qos = qos
            self.flags = flags
            self.group = group
        }
    }
    public var now: SchedulerTimeType { .init(.now()) }
    public var minimumTolerance: SchedulerTimeType.Stride { .nanoseconds(0) }

    public func schedule(options: SchedulerOptions?, _ action: @escaping () -> Void) {
        let opts = options ?? .init()
        async(group: opts.group, qos: opts.qos, flags: opts.flags, execute: action)
    }
    public func schedule(after date: SchedulerTimeType, tolerance: SchedulerTimeType.Stride,
                         options: SchedulerOptions?, _ action: @escaping () -> Void) {
        let opts = options ?? .init()
        asyncAfter(deadline: date.dispatchTime, qos: opts.qos, flags: opts.flags, execute: action)
    }
    public func schedule(after date: SchedulerTimeType, interval: SchedulerTimeType.Stride,
                         tolerance: SchedulerTimeType.Stride, options: SchedulerOptions?,
                         _ action: @escaping () -> Void) -> Cancellable {
        precondition(interval.nanoseconds > 0)
        let opts = options ?? .init()
        let timer = tirolTimer(self)
        timer.setEventHandler(qos: opts.qos, flags: opts.flags, handler: action)
        dispatch_source_set_timer(timer, date.dispatchTime.rawValue, UInt64(interval.nanoseconds),
                                  UInt64(max(0, tolerance.nanoseconds)))
        timer.resume()
        return AnyCancellable { dispatch_source_cancel(timer) }
    }
}
