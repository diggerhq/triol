// SPDX-License-Identifier: Apache-2.0
@_exported import DispatchABI

public typealias DispatchQueue = OS_dispatch_queue
public typealias DispatchSource = OS_dispatch_source
public typealias DispatchSemaphore = OS_dispatch_semaphore
public typealias DispatchGroup = OS_dispatch_group
public typealias DispatchBlock = @convention(block) () -> Void

public struct DispatchWorkItemFlags: OptionSet {
    public let rawValue: UInt
    public init(rawValue: UInt) { self.rawValue = rawValue }
    public static let barrier = Self(rawValue: 1)
}

public struct DispatchQoS {
    public static let unspecified = DispatchQoS(qosClass: 0, relativePriority: 0)
    public static let utility = DispatchQoS(qosClass: 0x11, relativePriority: 0)
    let qosClass: UInt32
    let relativePriority: Int32
    func wrap(_ flags: DispatchWorkItemFlags, _ block: @escaping DispatchBlock) -> DispatchBlock {
        if flags.isEmpty && qosClass == 0 { return block }
        return tirolBlock(flags.rawValue, qosClass, relativePriority, block)
    }
}

public enum DispatchTimeInterval {
    case seconds(Int), milliseconds(Int), microseconds(Int), nanoseconds(Int), never
    var nanos: Int64 {
        func scaled(_ n: Int, _ factor: Int64) -> Int64 {
            let (v, overflow) = Int64(n).multipliedReportingOverflow(by: factor)
            return overflow ? (n < 0 ? .min : .max) : v
        }
        switch self {
        case .seconds(let n): return scaled(n, 1_000_000_000)
        case .milliseconds(let n): return scaled(n, 1_000_000)
        case .microseconds(let n): return scaled(n, 1_000)
        case .nanoseconds(let n): return Int64(n)
        case .never: return .max
        }
    }
}

public struct DispatchTime: Comparable {
    public let rawValue: UInt64
    public static func now() -> Self { Self(rawValue: dispatch_time(0, 0)) }
    public static func < (lhs: Self, rhs: Self) -> Bool { lhs.rawValue < rhs.rawValue }
}

public func + (time: DispatchTime, interval: DispatchTimeInterval) -> DispatchTime {
    if case .never = interval { return DispatchTime(rawValue: .max) }
    return DispatchTime(rawValue: dispatch_time(time.rawValue, interval.nanos))
}

func nanos(_ seconds: Double) -> Int {
    precondition(!seconds.isNaN)
    let value = seconds * 1_000_000_000
    return value >= Double(Int.max) ? .max : value <= Double(Int.min) ? .min : Int(value)
}

public func + (time: DispatchTime, seconds: Double) -> DispatchTime {
    time + .nanoseconds(nanos(seconds))
}

public class DispatchWorkItem {
    let block: UnsafeMutableRawPointer
    public init(flags: DispatchWorkItemFlags = [], block: @escaping DispatchBlock) {
        self.block = tirolCreateItem(flags.rawValue, block)
    }
    deinit { tirolReleaseItem(block) }
    public func cancel() { tirolCancelItem(block) }
    public var isCancelled: Bool { tirolCancelled(block) != 0 }
}

extension DispatchQueue {
    public static var main: DispatchQueue { dispatch_get_main_queue() }
    public func async(group: DispatchGroup? = nil, qos: DispatchQoS = .unspecified,
                      flags: DispatchWorkItemFlags = [], execute block: @escaping DispatchBlock) {
        let work = qos.wrap(flags, block)
        if let group { dispatch_group_async(group, self, work) }
        else { dispatch_async(self, work) }
    }
    public func async(execute item: DispatchWorkItem) { tirolSubmit(self, item.block) }
    public func asyncAfter(deadline: DispatchTime, qos: DispatchQoS = .unspecified,
                           flags: DispatchWorkItemFlags = [], execute block: @escaping DispatchBlock) {
        dispatch_after(deadline.rawValue, self, qos.wrap(flags, block))
    }
    public func asyncAfter(deadline: DispatchTime, execute item: DispatchWorkItem) {
        tirolSubmitAfter(self, deadline.rawValue, item.block)
    }
}

extension DispatchSemaphore {
    public func wait() { _ = dispatch_semaphore_wait(self, UInt64.max) }
    @discardableResult public func signal() -> Int { dispatch_semaphore_signal(self) }
}

extension DispatchSource {
    public static func makeSignalSource(signal: Int32, queue: DispatchQueue? = nil) -> OS_dispatch_source_signal {
        tirolSignal(signal, queue)
    }
}

extension OS_dispatch_sourceProtocol {
    public func setEventHandler(qos: DispatchQoS = .unspecified, flags: DispatchWorkItemFlags = [],
                                handler: DispatchBlock?) {
        tirolHandler(self, handler.map { qos.wrap(flags, $0) })
    }
    public func resume() { tirolResume(self) }
}
