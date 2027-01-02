// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import Foundation

private func text(_ value: String) -> Text { Text(value) }

private func runs(_ output: _ViewOutputs) -> [Text.Run] {
    guard case .text(let runs) = output.node else { fatalError("expected text") }
    return runs
}

private func checkList<V: View>(_ value: V) {
    let items = V._makeViewList(view: .init(value), inputs: .init(.init(environment: .init())))
    precondition(items.items.count == 2 && V._viewListCount(inputs: .init()) == 2)
    precondition(V._viewListCount(inputs: .init(depth: 0)) == nil)
    guard case .failure(.depthLimit) = V._makeView(view: .init(value),
        inputs: .init(environment: .init(), depth: 0)).node else { fatalError("depth") }
}

@main struct Tests {
    static func main() {
        let session = TextSelectionSession()
        let plain = text("build")
        _ = session.mount(plain)
        precondition(!session.begin(leaf: 0, at: 1))
        let pair = TupleView((plain, text("secret").textSelection(.disabled))).textSelection(.enabled)
        checkList(pair)
        _ = session.mount(pair)
        precondition(session.strings == ["build"])
        precondition(!session.begin(leaf: 1, at: 0))
        let group = TupleView((plain.textSelection(.enabled), plain)).textSelection(.disabled)
        _ = session.mount(group)
        precondition(session.strings == ["build"])
        let repeated = TupleView((plain, plain)).textSelection(.enabled)
        _ = session.mount(repeated)
        precondition(session.begin(leaf: 1, at: 0))
        session.extend(to: 5)
        guard case .group(let children) = session.redraw(repeated).node else { fatalError("tuple") }
        precondition(runs(.init(children[0]))[0].foreground == .primary)
        precondition(runs(.init(children[1]))[0].foreground == .blue)
        let family = "👩‍👩‍👧"
        let label = (text("Ae").bold().foregroundColor(.red) +
                     text("\u{301}" + family + "!").foregroundColor(.blue)).textSelection(.enabled)
        _ = session.mount(label)
        precondition(session.begin(leaf: 0, at: 3) && session.selectedText == nil)
        session.extend(to: 1)
        precondition(session.selectedText == "é" + family)
        let styled = runs(session.redraw(label))
        precondition(styled.map(\.string) == ["A", "e", "\u{301}" + family, "!"])
        precondition(styled.map(\.foreground) == [.red, .blue, .orange, .blue])
        precondition(styled[1].font == Font.body.bold())
        session.extend(to: -1)
        precondition(session.selectedText == "Aé" + family)
        session.clear()
        precondition(session.selectedText == nil && runs(session.redraw(label)).count == 2)
        let rich = Text(AttributedString("build 123")).textSelection(.enabled)
        _ = session.mount(rich)
        precondition(session.begin(leaf: 0, at: 6))
        session.extend(to: Int.max)
        precondition(session.selectedText == "123")
        _ = session.redraw(plain.textSelection(.enabled))
        precondition(session.selectedText == nil && session.strings == ["build"])
        precondition(!session.begin(leaf: 0, at: 6))
        _ = session.mount(plain)
        precondition(session.strings.isEmpty)
        print("PASS selection inheritance, list, clipping, graphemes, styled runs and stale selection")
    }
}
