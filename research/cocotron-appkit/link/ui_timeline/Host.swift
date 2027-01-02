// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import Foundation

private func runs(_ node: _ViewOutputs.Node) -> String {
    switch node {
    case .text(let runs): return runs.map(\.string).joined()
    case .layout(_, let children), .group(let children): return children.map(runs).joined(separator: "|")
    default: return ""
    }
}

// Renders one snapshot at a date and collects the next dates it asks for.
private func snapshot<V: View>(_ view: V, at date: Date?, mode: TimelineScheduleMode = .normal)
    -> (text: String, next: [Date]) {
    var next: [Date] = []
    var environment = EnvironmentValues()
    environment.timelineDate = date
    environment.timelineMode = mode
    environment.onTimeline { next.append($0) }
    let node = V._makeView(view: .init(view), inputs: .init(environment: environment)).node
    return (runs(node), next)
}

private func seconds<S: TimelineSchedule>(_ schedule: S, from start: Date, mode: TimelineScheduleMode = .normal,
                                          count: Int) -> [Double] {
    Array(schedule.entries(from: start, mode: mode).prefix(count)).map { $0.timeIntervalSince(start) }
}

private func near(_ a: [Double], _ b: [Double]) -> Bool {
    a.count == b.count && zip(a, b).allSatisfy { abs($0 - $1) < 1e-9 }
}

// Explicit dates, for a schedule whose entries do not start at the snapshot.
private struct Explicit: TimelineSchedule {
    let dates: [Date]
    func entries(from startDate: Date, mode: TimelineScheduleMode) -> [Date] { dates }
}

private func stamp(_ date: Date) -> String { String(Int(date.timeIntervalSinceReferenceDate.rounded(.down))) }

@main struct Tests {
    static func main() {
        let t = Date(timeIntervalSinceReferenceDate: 1_000_030)  // 10 s past a minute

        // Animation entries step by the interval, at most one 60 Hz frame apart.
        precondition(near(seconds(.animation, from: t, count: 3), [0, 1.0 / 60, 2.0 / 60]))
        precondition(near(seconds(.animation(minimumInterval: 0.5), from: t, count: 3), [0, 0.5, 1]))
        precondition(near(seconds(.animation(minimumInterval: 0.001), from: t, count: 2), [0, 1.0 / 60]))
        // Low frequency stretches the step to a second; paused yields only the start.
        precondition(near(seconds(.animation(minimumInterval: 0.5), from: t, mode: .lowFrequency, count: 2), [0, 1]))
        precondition(near(seconds(.animation(minimumInterval: 2), from: t, mode: .lowFrequency, count: 2), [0, 2]))
        precondition(near(seconds(.animation(paused: true), from: t, count: 3), [0]))

        // Every minute: the start, then each minute boundary.
        precondition(near(seconds(.everyMinute, from: t, count: 3), [0, 50, 110]))
        let boundary = Date(timeIntervalSinceReferenceDate: 1_000_020)
        precondition(near(seconds(.everyMinute, from: boundary, count: 2), [0, 60]))

        // The content sees the snapshot's date and asks for the next entry.
        let clock = TimelineView(.everyMinute) { context in Text(stamp(context.date)) }
        var s = snapshot(clock, at: t)
        precondition(s.text == "1000030")
        precondition(s.next == [Date(timeIntervalSinceReferenceDate: 1_000_080)])
        s = snapshot(clock, at: Date(timeIntervalSinceReferenceDate: 1_000_080))
        precondition(s.text == "1000080" && s.next == [Date(timeIntervalSinceReferenceDate: 1_000_140)])
        let frames = TimelineView(.animation(minimumInterval: 0.25)) { context in Text(stamp(context.date)) }
        s = snapshot(frames, at: t)
        precondition(s.text == "1000030" && s.next == [t.addingTimeInterval(0.25)])
        // A paused animation draws once and asks for nothing.
        s = snapshot(TimelineView(.animation(paused: true)) { context in Text(stamp(context.date)) }, at: t)
        precondition(s.text == "1000030" && s.next.isEmpty)

        // The content shows the latest entry at or before the snapshot.
        let explicit = Explicit(dates: [t.addingTimeInterval(-20), t.addingTimeInterval(-5), t.addingTimeInterval(10)])
        s = snapshot(TimelineView(explicit) { context in Text(stamp(context.date)) }, at: t)
        precondition(s.text == "1000025" && s.next == [t.addingTimeInterval(10)])
        // With no entry yet, the snapshot's date; with none left, no request.
        s = snapshot(TimelineView(Explicit(dates: [t.addingTimeInterval(10)])) { Text(stamp($0.date)) }, at: t)
        precondition(s.text == "1000030" && s.next == [t.addingTimeInterval(10)])
        s = snapshot(TimelineView(Explicit(dates: [t.addingTimeInterval(-10)])) { Text(stamp($0.date)) }, at: t)
        precondition(s.text == "1000020" && s.next.isEmpty)

        // Cadence is live normally; low frequency reports seconds or minutes.
        func cadence<S: TimelineSchedule>(_ schedule: S, _ mode: TimelineScheduleMode) -> String {
            snapshot(TimelineView(schedule) { Text("\($0.cadence)") }, at: t, mode: mode).text
        }
        precondition(cadence(.everyMinute, .normal) == "live")
        precondition(cadence(.animation, .lowFrequency) == "seconds")
        precondition(cadence(.everyMinute, .lowFrequency) == "seconds")
        precondition(cadence(Explicit(dates: [t, t.addingTimeInterval(120)]), .lowFrequency) == "minutes")

        // Without a host date the snapshot uses the current date.
        let before = Date()
        s = snapshot(TimelineView(.animation) { context in Text(stamp(context.date)) }, at: nil)
        let shown = Double(s.text)!
        precondition(shown >= before.timeIntervalSinceReferenceDate.rounded(.down) && shown <= Date().timeIntervalSinceReferenceDate)

        // Nested timelines each ask for their own next date.
        let nested = TimelineView(.everyMinute) { outer in
            TimelineView(.animation(minimumInterval: 1)) { inner in Text(stamp(outer.date) + ":" + stamp(inner.date)) }
        }
        s = snapshot(nested, at: t)
        precondition(s.text == "1000030:1000030")
        precondition(s.next == [Date(timeIntervalSinceReferenceDate: 1_000_080), t.addingTimeInterval(1)])
        print("PASS timeline")
    }
}
