// SPDX-License-Identifier: Apache-2.0
private func runs(_ result: _ViewOutputs) -> [Text.Run] {
    guard case .text(let spans) = result.node else { fatalError("expected text") }
    return spans
}

private func render<V: View>(_ value: V) -> ImagePlane {
    let input = _ViewInputs(environment: .init())
    let spans = runs(V._makeView(view: .init(value), inputs: input))
    return FontFiles().render(spans, in: .light)!
}

private func checkList<V: View>(_ value: V) {
    var env = EnvironmentValues()
    env.font = .title
    let items = V._makeViewList(view: .init(value), inputs: .init(.init(environment: env))).items
    precondition(items.count == 2 && V._viewListCount(inputs: .init()) == 2)
    precondition(runs(items[0])[0].font == .title.monospaced())
    precondition(runs(items[1])[0].font == .title)
    precondition(V._viewListCount(inputs: .init(depth: 0)) == nil)
    guard case .failure(.depthLimit) = V._makeView(view: .init(value),
        inputs: .init(environment: env, depth: 0)).node else { fatalError("depth") }
}

@main struct MonoTests {
    static func main() {
        let narrow = Text(String("iiii"))
        let wide = Text(String("WWWW"))
        checkList(TupleView((narrow, wide.monospaced(false))).monospaced())
        precondition(render(narrow).width < render(wide).width)
        let a = render(narrow.monospaced())
        let b = render(wide.monospaced())
        precondition(a.width == b.width && a.bytes != b.bytes)
        precondition(render(narrow.monospaced(false)).bytes == render(narrow).bytes)
        let heavy = render(narrow.bold().monospaced())
        precondition(heavy.width == a.width && heavy.bytes != a.bytes)
        precondition(render(narrow.font(.title).monospaced()).width > a.width)
        print("PASS nested font scopes, list depth, size, weight and fixed advances")
    }
}
