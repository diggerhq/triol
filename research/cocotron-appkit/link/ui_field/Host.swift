// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI

private func fit<V: View>(_ view: V) -> LayoutResult? {
    let node = V._makeView(view: .init(view), inputs: .init(environment: .init())).node
    return LayoutResult.fit(node, width: nil, height: nil) { runs, _, _ in
        (Double(2 * runs.map(\.string).joined().count), 4)
    }
}

private func runs(_ output: _ViewOutputs) -> [Text.Run] {
    func find(_ node: _ViewOutputs.Node) -> [Text.Run]? {
        switch node {
        case .text(let runs): return runs
        case .layout(_, let children), .group(let children): return children.lazy.compactMap(find).first
        default: return nil
        }
    }
    guard let found = find(output.node) else { fatalError("text leaf") }
    return found
}

private func pixels<V: View>(_ view: V, _ scheme: ColorScheme) -> (Int, Int) -> [UInt8] {
    var environment = EnvironmentValues()
    environment.colorScheme = scheme
    let p = ImageRenderer(content: view).raster(environment: environment)!
    return { x, y in
        let i = 4 * ((y < 0 ? p.height + y : y) * p.width + (x < 0 ? p.width + x : x))
        return Array(p.bytes[i..<i + 4])
    }
}

private struct Inset: TextFieldStyle {
    func _body(configuration: TextField<_Label>) -> some View { configuration.padding(3) }
}

@main struct Tests {
    static func main() {

        let session = KeyboardSession()
        let a = FocusState<Bool>(), b = FocusState<Bool>()
        var value = "", log: [String] = []
        let text = Binding(get: { value }, set: { value = $0; log.append("=" + $0) })
        let field = TextField("Find", text: text,
                              onEditingChanged: { log.append($0 ? "begin" : "end") },
                              onCommit: { log.append("commit") })
        let root = field
            .onSubmit { log.append("inner") }
            .onSubmit(of: .search) { log.append("search") }
            .onSubmit(of: [.text, .search]) { log.append("outer") }
            .focused(a.projectedValue)
        func type(_ key: KeyEquivalent, _ flags: EventModifiers = []) {
            precondition(session.keyDown(key, modifiers: flags))
            precondition(session.keyUp(key, modifiers: flags))
        }

        // An empty field shows its title in the placeholder tint, then its value.
        var shown = runs(session.mount(root))
        precondition(shown.map(\.string) == ["Find"] && shown[0].foreground == Color.primary.opacity(0.25))
        precondition(!session.keyDown(KeyEquivalent("x")))
        a.wrappedValue = true
        type(KeyEquivalent("h"))
        // Editing begins with the first change and survives remounts.
        shown = runs(session.mount(root))
        precondition(shown.map(\.string) == ["h"] && shown[0].foreground != Color.primary.opacity(0.25))
        type(KeyEquivalent("i"))
        precondition(log == ["begin", "=h", "=hi"])
        // Return submits: the session ends, onCommit runs, then text-trigger actions inner first.
        type(.return)
        precondition(value == "hi" && log == ["begin", "=h", "=hi", "end", "commit", "inner", "outer"])
        log.removeAll()
        type(.return, .shift)
        precondition(log == ["commit", "inner", "outer"])
        precondition(!session.keyDown(.return, modifiers: .command))
        log.removeAll()
        type(.delete)
        precondition(log == ["begin", "=h"])

        // Moving focus ends the session before the other field takes the key.
        var other = ""
        let second = TextField("Other", text: Binding(get: { other }, set: { other = $0 }),
                               onEditingChanged: { log.append($0 ? "begin2" : "end2") })
            .focused(b.projectedValue)
        _ = session.mount(TupleView((root, second)))
        a.wrappedValue = false
        b.wrappedValue = true
        type(KeyEquivalent("z"))
        precondition(other == "z" && log == ["begin", "=h", "end", "begin2"])
        session.resignFocus()
        precondition(log.last == "end2" && !b.wrappedValue)

        // An unfocusable field still renders but takes no input.
        log.removeAll()
        let locked = field.focusable(false).focused(a.projectedValue)
        precondition(runs(session.mount(locked)).map(\.string) == ["h"])
        a.wrappedValue = true
        precondition(!session.keyDown(KeyEquivalent("q")) && value == "h" && log.isEmpty)
        // The innermost setting wins, so only an unlocked field edits again.
        _ = session.mount(locked.focusable())
        precondition(!session.keyDown(KeyEquivalent("q")) && value == "h")
        _ = session.mount(field.focusable().focused(a.projectedValue))
        type(KeyEquivalent("q"))
        precondition(value == "hq")
        a.wrappedValue = false

        // The default bezel insets the text by 4 and 2 points inside a 1 point edge.
        let bare = TextField("ab", text: .constant(""))
        precondition(fit(bare).map { [$0.width, $0.height] } == [14, 10])
        let plain = bare.textFieldStyle(PlainTextFieldStyle())
        precondition(fit(plain).map { [$0.width, $0.height] } == [4, 4])
        precondition(fit(TupleView((bare, bare)).textFieldStyle(Inset())).map { [$0.width, $0.height] } == [10, 10])
        // Styles pass the configuration; the innermost style wins.
        precondition(fit(bare.textFieldStyle(PlainTextFieldStyle()).textFieldStyle(Inset())).map(\.width) == 4)

        // Pixels: the edge is a quarter of the primary color, the inset is the text background.
        for scheme in [ColorScheme.light, .dark] {
            let px = pixels(bare, scheme), pl = pixels(plain, scheme)
            let edge: [UInt8] = scheme == .dark ? [255, 255, 255, 64] : [0, 0, 0, 64]
            let inset: [UInt8] = scheme == .dark ? [31, 31, 31, 255] : [255, 255, 255, 255]
            precondition(px(0, 0) == edge && px(-1, -1) == edge && px(1, 1) == inset && px(-2, -2) == inset)
            precondition(pl(0, 0) == [0, 0, 0, 0] && pl(1, 1) == [0, 0, 0, 0])
        }
        print("PASS text fields: placeholder, single-line editing sessions, submit order, focus loss, focusable and styles")
    }
}
