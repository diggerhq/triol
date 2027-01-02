// SPDX-License-Identifier: Apache-2.0
import Dispatch
import Combine

public struct Settings {
    public let flags: DispatchWorkItemFlags
    public let item: DispatchWorkItem
    public let options: DispatchQueue.SchedulerOptions
    public let delay: DispatchQueue.SchedulerTimeType.Stride
}
public func signalSource(_ number: Int32, _ handler: @escaping DispatchBlock) -> OS_dispatch_source_signal {
    let source = DispatchSource.makeSignalSource(signal: number, queue: .main)
    source.setEventHandler(handler: handler)
    source.resume()
    return source
}

@_optimize(none)
@inline(never)
private func enqueue<S: Scheduler>(_ scheduler: S, _ action: @escaping () -> Void) {
    scheduler.schedule(options: nil, action)
}

@_cdecl("queueProbe")
public func queueProbe(_ gate: DispatchSemaphore, _ drain: @convention(c) () -> Void) -> Int32 {
    let q = DispatchQueue.main
    let now = DispatchTime.now()
    guard now + .milliseconds(1000) == now + .seconds(1),
          now + 0.5 == now + .milliseconds(500), now < now + 0.001 else { return 10 }
    typealias Stride = DispatchQueue.SchedulerTimeType.Stride
    guard Stride.milliseconds(1000) == Stride.seconds(1) else { return 11 }
    let flags = DispatchWorkItemFlags()
    var sequence = 0
    let cancelled = DispatchWorkItem(flags: flags) { sequence = -100 }
    guard !cancelled.isCancelled else { return 12 }
    q.async(execute: cancelled)
    cancelled.cancel()
    guard cancelled.isCancelled else { return 13 }
    q.async(flags: flags) { sequence = sequence * 10 + 1 }
    enqueue(q) { sequence = sequence * 10 + 2 }
    let work = DispatchWorkItem { sequence = sequence * 10 + 3; gate.signal() }
    q.asyncAfter(deadline: now + .milliseconds(-1), execute: work)
    q.asyncAfter(deadline: now + .milliseconds(-1)) { sequence = sequence * 10 + 4 }
    guard sequence == 0 else { return 14 }
    drain()
    guard sequence == 1234 else { return 15 }
    gate.wait()
    return 37
}
