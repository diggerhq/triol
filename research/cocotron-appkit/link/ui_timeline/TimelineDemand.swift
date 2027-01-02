// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import struct Foundation.Date

// Binds the timeline imports the way Ghostty's view code does.
public struct TimelineDemand {
    public var frames: TimelineView<AnimationTimelineSchedule, Text>
    public var minutes: TimelineView<EveryMinuteTimelineSchedule, Text>

    public init(_ content: @escaping (Date) -> Text) {
        frames = TimelineView(.animation(minimumInterval: 0.5, paused: false)) { content($0.date) }
        minutes = TimelineView(.everyMinute) { content($0.date) }
    }
    public var erased: [any View] { [frames, minutes] }
}
