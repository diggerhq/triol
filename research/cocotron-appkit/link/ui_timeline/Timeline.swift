// SPDX-License-Identifier: Apache-2.0
// Timeline views in snapshots. The host supplies each snapshot's date and
// collects the date at which every timeline next wants a snapshot.
import struct Foundation.Date

public enum TimelineScheduleMode: Sendable {
    case normal
    case lowFrequency
}

public protocol TimelineSchedule {
    typealias Mode = TimelineScheduleMode
    associatedtype Entries: Sequence where Entries.Element == Date
    func entries(from startDate: Date, mode: TimelineScheduleMode) -> Entries
}

// Dates at a fixed step from the start. Without a minimum interval the step
// is one frame at 60 Hz; low frequency stretches it to at least a second. A
// paused schedule yields only its start.
public struct AnimationTimelineSchedule: TimelineSchedule, Sendable {
    let minimumInterval: Double?
    let paused: Bool

    public init(minimumInterval: Double? = nil, paused: Bool = false) {
        self.minimumInterval = minimumInterval
        self.paused = paused
    }

    public func entries(from start: Date, mode: TimelineScheduleMode) -> Entries {
        var step = max(minimumInterval ?? 1.0 / 60, 1.0 / 60)
        if mode == .lowFrequency { step = max(step, 1) }
        return Entries(date: start, step: paused ? nil : step)
    }

    public struct Entries: Sequence, IteratorProtocol, Sendable {
        var date: Date?
        let step: Double?
        public mutating func next() -> Date? {
            defer { date = step.flatMap { step in date.map { $0.addingTimeInterval(step) } } }
            return date
        }
    }
}

// The start, then the beginning of each following minute.
@frozen public struct EveryMinuteTimelineSchedule: TimelineSchedule, Sendable {
    @inlinable public init() {}

    public func entries(from start: Date, mode: TimelineScheduleMode) -> Entries {
        Entries(date: start)
    }

    public struct Entries: Sequence, IteratorProtocol, Sendable {
        var date: Date
        var started = false
        public mutating func next() -> Date? {
            guard started else {
                started = true
                return date
            }
            let seconds = date.timeIntervalSinceReferenceDate
            date = Date(timeIntervalSinceReferenceDate: ((seconds / 60).rounded(.down) + 1) * 60)
            return date
        }
    }
}

extension TimelineSchedule where Self == AnimationTimelineSchedule {
    @_alwaysEmitIntoClient public static var animation: AnimationTimelineSchedule { .init() }
    @_alwaysEmitIntoClient public static func animation(minimumInterval: Double? = nil, paused: Bool = false)
        -> AnimationTimelineSchedule {
        .init(minimumInterval: minimumInterval, paused: paused)
    }
}

extension TimelineSchedule where Self == EveryMinuteTimelineSchedule {
    @_alwaysEmitIntoClient public static var everyMinute: EveryMinuteTimelineSchedule { .init() }
}

public struct TimelineView<Schedule: TimelineSchedule, Content> {
    let schedule: Schedule
    let content: (Context) -> Content

    public struct Context {
        public enum Cadence: Comparable, Sendable { case live, seconds, minutes }
        // The latest schedule entry at or before the snapshot's date.
        public let date: Date
        public let cadence: Cadence
    }
}

private enum SnapshotDate: EnvironmentKey {
    static var defaultValue: Date? { nil }
}

private enum SnapshotMode: EnvironmentKey {
    static var defaultValue: TimelineScheduleMode { .normal }
}

private enum Scheduler: EnvironmentKey {
    static var defaultValue: ((Date) -> Void)? { nil }
}

extension EnvironmentValues {
    // The snapshot's date; the current date when the host gives none.
    @_spi(Tirol) public var timelineDate: Date? {
        get { self[SnapshotDate.self] }
        set { self[SnapshotDate.self] = newValue }
    }
    // Low frequency when the host updates the window rarely.
    @_spi(Tirol) public var timelineMode: TimelineScheduleMode {
        get { self[SnapshotMode.self] }
        set { self[SnapshotMode.self] = newValue }
    }
    // Receives each timeline's next entry after the snapshot's date.
    @_spi(Tirol) public mutating func onTimeline(_ schedule: @escaping (Date) -> Void) {
        self[Scheduler.self] = schedule
    }
}

// Entries are read from the snapshot's date, at most this many.
private let entryLimit = 4096

extension TimelineView: View where Content: View {
    public init(_ schedule: Schedule, content: @escaping (Context) -> Content) {
        self.schedule = schedule
        self.content = content
    }

    public var body: Never { preconditionFailure("content needs a snapshot date") }

    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let environment = inputs.environment
        let now = environment.timelineDate ?? Date()
        let mode = environment.timelineMode
        var entries = view.value.schedule.entries(from: now, mode: mode).makeIterator()
        var current: Date?
        var next: Date?
        for _ in 0..<entryLimit {
            guard let date = entries.next() else { break }
            if date > now {
                next = date
                break
            }
            current = date
        }
        if let next { environment[Scheduler.self]?(next) }
        let date = current ?? now
        var cadence = Context.Cadence.live
        if mode == .lowFrequency, let next {
            cadence = next.timeIntervalSince(date) < 60 ? .seconds : .minutes
        }
        let content = view.value.content(Context(date: date, cadence: cadence))
        return Content._makeView(view: .init(content), inputs: _ViewInputs(environment: environment, depth: inputs.depth - 1))
    }

    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}
