// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI

@main struct Test {
    static func main() {
        let session = KeyboardSession()
        let a = FocusState<Bool>(), b = FocusState<Bool>()
        var value = "I", other = "", writes: [String] = []
        let binding = Binding(get: { value }, set: { value = $0; writes.append($0) })
        let first = TextEditor(text: binding).focused(a.projectedValue)
        let second = TextEditor(text: Binding(get: { other }, set: { other = $0.uppercased() }))
            .focused(b.projectedValue)
        let root = TupleView((first, second))
        func type(_ key: KeyEquivalent, _ flags: EventModifiers = []) {
            precondition(session.keyDown(key, modifiers: flags))
            precondition(session.keyUp(key, modifiers: flags))
        }
        func check(_ output: _ViewOutputs, _ expected: String) {
            guard case .text(let runs) = output.node else { fatalError() }
            precondition(runs.map(\.string).joined() == expected)
        }

        check(session.mount(first), "I")
        precondition(!session.keyDown(.delete))
        a.wrappedValue = true
        precondition(!session.keyDown(.space, modifiers: .command))
        precondition(!session.keyDown(.tab))
        precondition(!session.keyDown(.delete, repeated: true))
        type(.delete)
        type(.delete)
        type(KeyEquivalent("A"), .shift)
        type(KeyEquivalent("d"))
        type(KeyEquivalent("d"))
        precondition(writes == ["", "A", "Ad", "Add"])
        check(session.mount(first), "Add")
        type(.leftArrow, .shift)
        type(.leftArrow, .shift)
        type(.return)
        type(KeyEquivalent("👩🏽‍💻"))
        precondition(value == "A\n👩🏽‍💻")
        type(.delete)
        type(.leftArrow)
        type(.deleteForward)
        precondition(value == "A")
        type(.rightArrow)
        precondition(session.keyDown(.delete))
        value = "external"
        precondition(session.keyUp(.delete) && value == "external")
        type(.space)
        precondition(value == "external ")
        precondition(session.keyDown(.delete) && !session.keyUp(.space))
        precondition(session.keyDown(.delete))
        _ = session.keyDown(.escape)
        precondition(!session.keyUp(.delete))
        precondition(session.keyDown(.delete))
        _ = session.mount(root)
        precondition(!session.keyUp(.delete))
        precondition(session.keyDown(.delete))
        a.wrappedValue = false
        b.wrappedValue = true
        precondition(!session.keyUp(.delete) && value == "external " && other.isEmpty)
        type(KeyEquivalent("ß"))
        type(KeyEquivalent("x"))
        precondition(other == "SSX")
        precondition(session.keyDown(.delete))
        session.resignFocus()
        precondition(!session.keyUp(.delete) && other == "SSX")
        let fixed = TextEditor(text: .constant("fixed")).focused(a.projectedValue)
        _ = session.mount(fixed)
        a.wrappedValue = true
        type(.delete)
        type(.space)
        check(session.mount(fixed), "fixed")
        var commands = ""
        let bare = TextEditor(text: binding)
        let move = Text(String("move")).onMoveCommand { _ in commands += "m" }
        let exit = Text(String("exit")).onExitCommand { commands += "e" }
        _ = session.mount(TupleView((bare, move, exit)))
        type(.leftArrow)
        type(.escape)
        precondition(commands == "me" && !session.keyDown(.space))
        value = ""
        _ = session.mount(first)
        type(KeyEquivalent("A"), .capsLock)
        type(KeyEquivalent("b"), [.capsLock, .shift])
        precondition(value == "Ab")
        precondition(!session.keyDown(.space, modifiers: [.capsLock, .command]))
        print("PASS translated Caps Lock input and unscoped commands after an unfocused editor")
        print("PASS live TextEditor, selection, Unicode, external writes, cancellation and focus transfer")
    }
}
