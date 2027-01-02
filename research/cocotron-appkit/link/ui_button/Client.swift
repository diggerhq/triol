// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI

public struct PressStyle: ButtonStyle {
    public init() {}
    public func makeBody(configuration: Configuration) -> some View {
        configuration.label.padding(configuration.isPressed ? 6 : 2)
    }
}

private final class Log {
    var actions: [String] = []
    var controls: [ButtonControl] = []
    var trigger: (() -> Void)?
}

private struct Manual: PrimitiveButtonStyle {
    let log: Log
    func makeBody(configuration: Configuration) -> some View {
        log.trigger = configuration.trigger
        return configuration.label
    }
}

private func size(_ output: _ViewOutputs) -> LayoutResult {
    LayoutResult.fit(output.node) { runs, _, _ in
        (Double(runs.reduce(0) { $0 + $1.string.count }) * 5, 12)
    }!
}

private func label(_ result: LayoutResult) -> String {
    guard let last = result.leaves.last, case .text(let runs) = last.node else { fatalError("label") }
    return runs.map(\.string).joined()
}

private func visit<V: View>(_ view: V, _ log: Log) -> [_ViewOutputs] {
    var env = EnvironmentValues()
    env.tintColor = .red
    env.onButton { log.controls.append($0) }
    return V._makeViewList(view: _GraphValue(view), inputs: .init(.init(environment: env))).items
}

public func exercise() {
    let log = Log()
    let key: LocalizedStringKey = "Go"
    let named = String("Cancel")
    let a = Button(key) { log.actions.append("go") }
    let b = Button(named) { log.actions.append("cancel") }
    var builds = 0
    let c = Button(action: { log.actions.append("save") }) {
        builds += 1
        return Text("Save").bold()
    }
    let buttons = TupleView((a, b.buttonStyle(PlainButtonStyle()), c.buttonStyle(BorderedProminentButtonStyle())))
        .buttonStyle(PressStyle())
    precondition(type(of: buttons)._viewListCount(inputs: .init()) == 3)
    let rendered = visit(buttons, log).map(size)
    precondition(rendered.map(label) == ["Go", "Cancel", "Save"])
    precondition(rendered.map(\.width) == [14, 30, 40])
    precondition(builds == 1 && log.controls.count == 3 && log.actions.isEmpty)

    let go = log.controls[0]
    go.release(inside: true)
    go.press()
    go.press()
    precondition(go.isPressed && size(go.snapshot()).width == 22)
    go.move(inside: false)
    precondition(!go.isPressed && size(go.snapshot()).width == 14)
    go.release(inside: false)
    go.press()
    go.cancel()
    go.release(inside: true)
    precondition(log.actions.isEmpty)
    go.press()
    go.move(inside: false)
    go.move(inside: true)
    go.release(inside: true)
    go.release(inside: true)
    precondition(!go.isPressed && log.actions == ["go"])

    let plain = log.controls[1]
    plain.press()
    precondition(size(plain.snapshot()).leaves[0].y == 1)
    plain.release(inside: true)
    precondition(size(plain.snapshot()).leaves[0].y == 0)
    let save = log.controls[2]
    save.press()
    let pressed = size(save.snapshot())
    guard case .color(let background) = pressed.leaves[0].node,
          case .text(let runs) = pressed.leaves[1].node else { fatalError("composition") }
    precondition(background.red == 1 && background.green == 0 && background.opacity == 0.65)
    precondition(pressed.leaves[0].width == 40 && pressed.leaves[0].height == 22)
    precondition(pressed.leaves[1].x == 10 && pressed.leaves[1].y == 5)
    precondition(runs.first?.foreground == .white && builds == 1)
    save.release(inside: true)
    precondition(log.actions == ["go", "cancel", "save"])

    let custom = Log()
    let primitive = Button("Manual") { log.actions.append("manual") }.buttonStyle(Manual(log: custom))
    precondition(visit(primitive, custom).count == 1)
    custom.controls[0].press()
    custom.controls[0].release(inside: true)
    precondition(log.actions.count == 3)
    custom.trigger?()
    precondition(log.actions.last == "manual")
    custom.trigger = nil
    log.controls.removeAll()
    custom.controls.removeAll()
    let shallow = _ViewInputs(environment: EnvironmentValues(), depth: 0)
    guard case .failure(.depthLimit) = type(of: buttons)._makeView(view: _GraphValue(buttons), inputs: shallow).node
        else { fatalError("depth limit") }
}

#if os(Linux)
@main struct Main {
    static func main() {
        exercise()
        print("PASS label construction, style scope, press, drag, release, cancellation and primitive trigger")
    }
}
#endif
