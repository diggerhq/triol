# ui_timeline: timeline views and their schedules

Ten of Ghostty's remaining strong SwiftUI imports: `TimelineView` and the
animation and every-minute schedules. Coverage rises from 595 to 605 of 654.

| Imports | Behavior |
| --- | --- |
| `TimelineView<>.init(_:content:)`, `TimelineView` Mn and View Mc | Calls its content with a context for the snapshot's date and reports the schedule's next entry after that date to the host. |
| `TimelineView.Context` Mn and `date` getter | The latest schedule entry at or before the snapshot's date, or the snapshot's date when no entry precedes it. Cadence is `live`. In low-frequency mode it is `seconds` or `minutes`, from the gap to the next entry. |
| `AnimationTimelineSchedule.init(minimumInterval:paused:)`, its Mn, VMa and TimelineSchedule Mc | Entries from the start at a fixed step. The step is the minimum interval, but never less than one 60 Hz frame; without an interval it is one frame. Low frequency stretches the step to at least a second. A paused schedule yields only its start. |
| `EveryMinuteTimelineSchedule` Mn | The start, then the beginning of each following minute. |

`Timeline.swift` also defines `TimelineSchedule`, `TimelineScheduleMode` and
the inlined `.animation`, `.animation(minimumInterval:paused:)` and
`.everyMinute` statics. Snapshots hold no state, so each snapshot reads
entries from its own date. The host sets `timelineDate` and `timelineMode` in
the environment and collects next dates through `onTimeline`. When it gives no
date, the snapshot uses the current date. It needs no layout, render or input
patch.

**Darwin Foundation stand-in:** `Context.date` returns `Foundation.Date`.
The source-built Darwin client's Foundation is the `URL.swift` stand-in from
`ui_routing`. With `--timeline`, that stand-in also compiles `Date.swift`: a
narrow `Date` in seconds since the reference date, read from
`CFAbsoluteTimeGetCurrent`. The Linux build uses the real Foundation and
leaves `Date.swift` out. The strict client has no Foundation, so SwiftUI
exports the stand-in's `Date` accessor and descriptor, as it does URL's.
The check requires that both bind to SwiftUI. It also checks that the strict
link fails against an image with the same exports minus Date.

**Linux checks** (`Host.swift`):
- animation steps, the frame floor, low frequency and pause
- minute boundaries from mid-minute and from a boundary
- content dates and next-date requests for both schedules, and for pause
- the latest entry at or before the snapshot, with entries before and after it
- cadence in normal and low-frequency modes
- the current date without a host date
- nested timelines each reporting their own next date

Eight mutations each fail at their own test:
- the minimum interval may go below a frame (`Host.swift:49`)
- low frequency keeps the step (`:51`)
- pause is ignored (`:53`)
- each minute is sixty seconds after the start, not a boundary (`:56`)
- the snapshot ignores the host's date (`:63`)
- the next date is not reported (`:64`)
- the earliest past entry is shown instead of the latest (`:77`)
- low frequency always reports seconds (`:91`)

**Separate client:** `TimelineDemand.swift` at `-O` binds all ten names. Its
other new names are `TimelineView` `VMa`, and `EveryMinuteTimelineSchedule`
`VN` and its TimelineSchedule conformance, which the init needs. The check adds
these three to the Darwin exports and requires them to lie outside Ghostty's
SwiftUI imports. On Linux the `date` getter mangles with
`FoundationEssentials`, so the Linux object binds nine of the ten.

**Wiring:** `ui_routing/check.py --timeline` implies `--effects`. Coverage is
`(654, 143, 605, 4)`. Stand-in fixups are pinned at 411 imports, 605 binds
and 3,578 rebases from the SDK replay of 655ee86f. The shared-Foundation
profile stays unpinned until its own replay.

**Limits:**
- Snapshots keep no appearance date, so a schedule's entries start at each
  snapshot rather than when the view appeared.
- The animation schedule assumes a 60 Hz display.
- The host decides when to take the next snapshot; nothing here runs a timer.
