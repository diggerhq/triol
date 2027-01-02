// SPDX-License-Identifier: Apache-2.0
import SwiftUI

enum Limit: EnvironmentKey { static var defaultValue: Int? { 7 } }
enum Other: EnvironmentKey { static var defaultValue: Int? { 8 } }
enum Selection: FocusedValueKey { typealias Value = String }
extension FocusedValues {
    var selection: String? {
        get { self[Selection.self] }
        set { self[Selection.self] = newValue }
    }
}

func checkLayout<T>(_ type: T.Type) {
    typealias Wrapper = Environment<T>
    precondition(MemoryLayout<Wrapper>.size == MemoryLayout<Wrapper.Content>.size)
    precondition(MemoryLayout<Wrapper>.stride == MemoryLayout<Wrapper.Content>.stride)
    precondition(MemoryLayout<Wrapper>.alignment == MemoryLayout<Wrapper.Content>.alignment)
}

func check() {
    checkLayout(Bool.self)
    checkLayout(Int?.self)
    checkLayout(ColorScheme.self)
    checkLayout((Int, Int, Int).self)
    var count = 0
    var root = EnvironmentValues(dismiss: DismissAction { count += 1 })
    root[Limit.self] = nil
    precondition(root[Limit.self] == nil && root[Other.self] == 8)
    precondition(Limit._valuesEqual(nil, nil) && !Limit._valuesEqual(1, 2))
    var child = root
    child[Limit.self] = 9
    child.colorScheme = .dark
    child.lineLimit = 3
    child.controlSize = .small
    child.multilineTextAlignment = .center
    precondition(root[Limit.self] == nil && child[Limit.self] == 9)
    precondition(root.lineLimit == nil && root.controlSize == .regular)
    precondition(root.multilineTextAlignment == .leading)
    child.dismiss()
    precondition(count == 1)
    let scheme = Environment(\.colorScheme)
    let dark = scheme.resolved(in: child)
    precondition(dark.wrappedValue == .dark)
    precondition(scheme.resolved(in: root).wrappedValue == .light)
    precondition(dark.resolved(in: root).wrappedValue == .dark)
    precondition(scheme.wrappedValue == .light)

    var focused = FocusedValues()
    var selection = FocusedValue(\.selection)
    focused.selection = "pane"
    selection.update(from: focused)
    let snapshot = focused
    focused.selection = nil
    precondition(selection.wrappedValue == "pane" && snapshot.selection == "pane")
    selection.update(from: focused)
    precondition(selection.wrappedValue == nil)

    let first = FocusState<Bool>()
    let second = FocusState<Bool>()
    let link = first.projectedValue
    link.wrappedValue = true
    precondition(first.wrappedValue && !second.wrappedValue)
    first.wrappedValue = false
    precondition(!link.wrappedValue)
    let pane = FocusState<Int?>()
    precondition(pane.wrappedValue == nil)
    pane.projectedValue.wrappedValue = 3
    precondition(pane.wrappedValue == 3)
}
check()
