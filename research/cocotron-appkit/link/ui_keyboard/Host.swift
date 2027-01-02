// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI

private enum Pane: FocusedValueKey { typealias Value = String }
extension FocusedValues {
    var pane: String? {
        get { self[Pane.self] }
        set { self[Pane.self] = newValue }
    }
}

@main struct Test {
    static func main() {
        let a = FocusState<Bool>(), b = FocusState<Bool>()
        var log: [String] = []
        let session = KeyboardSession()
        let q = KeyEquivalent("q")
        let left = Button("A") { log.append("A") }
            .focused(a.projectedValue).focusedValue(\.pane, "left")
            .keyboardShortcut(q).onExitCommand { log.append("exit") }
            .onMoveCommand { if $0 == .left { log.append("left") } }
        let right = Button("B") { log.append("B") }
            .keyboardShortcut(KeyboardShortcut(q)).focusedValue(\.pane, Optional("right"))
            .focused(b.projectedValue)
        let accept = Button("OK") { log.append("OK") }.keyboardShortcut(.defaultAction)
        let cancel = Button("Cancel") { log.append("cancel") }.keyboardShortcut(.cancelAction)
        let root = TupleView((left, right, accept, cancel))
        _ = session.mount(root)
        precondition(!session.keyDown(q, modifiers: .command))
        precondition(!session.keyDown(.leftArrow))
        a.wrappedValue = true
        precondition(session.focusedValues.pane == "left")
        precondition(!session.keyDown(q, modifiers: [.command, .shift]))
        precondition(session.keyDown(q, modifiers: .command))
        precondition(!session.keyDown(q, modifiers: .command, repeated: true))
        precondition(log.isEmpty && session.keyUp(q, modifiers: .command))
        precondition(!session.keyUp(q, modifiers: .command))
        precondition(session.keyDown(.leftArrow) && session.keyUp(.leftArrow))
        precondition(session.keyDown(q, modifiers: .command))
        precondition(session.keyDown(.escape) && session.keyUp(.escape))
        precondition(log == ["A","left","exit"])
        precondition(session.keyDown(q, modifiers: .command))
        a.wrappedValue = false
        b.wrappedValue = true
        precondition(!session.keyUp(q, modifiers: .command))
        precondition(session.focusedValues.pane == "right")
        precondition(session.keyDown(q, modifiers: .command) && session.keyUp(q, modifiers: .command))
        precondition(session.keyDown(.return) && session.keyUp(.return))
        precondition(session.keyDown(.escape) && session.keyUp(.escape))
        precondition(session.keyDown(q, modifiers: .command))
        session.resignFocus()
        precondition(!b.wrappedValue && session.focusedValues.pane == nil && !session.keyUp(q, modifiers: .command))
        precondition(session.keyDown(.return) && !session.keyUp(.space))
        precondition(session.keyDown(.return))
        _ = session.mount(left.focusedValue(\.pane, Optional<String>.none))
        precondition(!session.keyUp(.return))
        precondition(log == ["A","left","exit","B","OK","cancel"])
        _ = session.mount(Text(String("A")).focused(a.projectedValue)
            .focusedValue(\.pane, Optional<String>.none).focusedValue(\.pane, "outer"))
        a.wrappedValue = true
        precondition(session.focusedValues.pane == nil)
        let orphan = Button("Detached") { log.append("detached") }.keyboardShortcut(q).focused(b.projectedValue)
        _ = session.mount(orphan)
        precondition(!session.keyDown(q, modifiers: .command))
        precondition(KeyEquivalent.home.character == "\u{f729}" && EventModifiers.command.rawValue == 1 << 20)
        print("PASS focused shortcuts, moves, exit, nil removal, fallback, repeat, blur and remount")
    }
}
