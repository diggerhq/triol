// SPDX-License-Identifier: Apache-2.0
import Combine
#if os(Linux)
import Foundation
#else
@_exported import TirolTimerInterop
public typealias Timer = NSTimer
public typealias RunLoop = NSRunLoop
extension RunLoop {
    public typealias Mode = NSRunLoopMode
}
#endif

extension RunLoop {
    public struct SchedulerOptions {
        public init() {}
    }
}

extension Timer {
    public static func publish(every interval: TimeInterval, tolerance: TimeInterval? = nil,
                               on runLoop: RunLoop, in mode: RunLoop.Mode,
                               options: RunLoop.SchedulerOptions? = nil) -> TimerPublisher {
        TimerPublisher(interval: interval, tolerance: tolerance, runLoop: runLoop,
                       mode: mode, options: options)
    }

    public final class TimerPublisher: ConnectablePublisher {
        public typealias Output = Date
        public typealias Failure = Never
        public let interval: TimeInterval
        public let tolerance: TimeInterval?
        public let runLoop: RunLoop
        public let mode: RunLoop.Mode
        public let options: RunLoop.SchedulerOptions?
        private let ticks = PassthroughSubject<Date, Never>()

        public init(interval: TimeInterval, tolerance: TimeInterval? = nil,
                    runLoop: RunLoop, mode: RunLoop.Mode,
                    options: RunLoop.SchedulerOptions? = nil) {
            self.interval = interval
            self.tolerance = tolerance
            self.runLoop = runLoop
            self.mode = mode
            self.options = options
        }

        public func receive<S: Subscriber>(subscriber: S) where S.Input == Date, S.Failure == Never {
            ticks.receive(subscriber: subscriber)
        }

        public func connect() -> Cancellable {
            let fire: @Sendable (Timer) -> Void = { [self] _ in ticks.send(Date()) }
#if os(Linux)
            let timer = Timer(fire: Date(timeIntervalSinceNow: interval), interval: interval, repeats: true, block: fire)
#else
            let timer = Timer.repeatingTimer(interval, repeats: true, block: fire)
#endif
            if let tolerance = tolerance { timer.tolerance = tolerance }
            runLoop.add(timer, forMode: mode)
            return AnyCancellable { timer.invalidate() }
        }
    }
}
