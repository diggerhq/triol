// SPDX-License-Identifier: Apache-2.0
import SwiftUI

struct Pane: Equatable {
    var title: String
    var tabs: [Int]
}

struct Window {
    @State var pane = Pane(title: "initial", tabs: [])
}

struct Editor {
    @Binding var title: String
}

let window = Window()
let independent = Window()
let copy = window
let editor = Editor(title: window.$pane.title)
let projected = editor.$title
copy.pane.tabs.append(3)
editor.title = "updated"
precondition(window.pane == Pane(title: "updated", tabs: [3]))
window.pane.title = "new"
precondition(projected.wrappedValue == "new")
precondition(independent.pane == Pane(title: "initial", tabs: []))

func escapingBinding() -> Binding<Int?> {
    State<Int?>(wrappedValue: nil).projectedValue
}
let escaped = escapingBinding()
precondition(escaped.wrappedValue == nil)
escaped.wrappedValue = 42
precondition(escaped.wrappedValue == 42)

var source = window.pane
var writes = [Pane]()
let live = Binding(get: { source }, set: {
    writes.append($0)
    source = $0
})
let tabs = live.tabs
source.title = "external"
tabs.wrappedValue.append(4)
precondition(writes == [Pane(title: "external", tabs: [3, 4])])
precondition(live.wrappedValue == writes[0])

let fixed = Binding.constant(source)
fixed.title.wrappedValue = "ignored"
fixed.wrappedValue = independent.pane
precondition(fixed.wrappedValue == source)
print("PASS state copies, isolation, projections, lifetime, writeback and constants")
