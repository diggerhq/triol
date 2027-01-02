// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import struct Foundation.URL

private func render<V: View>(_ view: V, _ environment: EnvironmentValues = .init()) -> _ViewOutputs {
    V._makeView(view: .init(view), inputs: .init(environment: environment))
}

private func size<V: View>(_ view: V) -> [Double] {
    let node = render(view).node
    let r = LayoutResult.fit(node, width: nil, height: nil) { runs, _, _ in
        (Double(2 * runs.map(\.string).joined().count), 4)
    }!
    return [r.width, r.height]
}

private func runs(_ node: _ViewOutputs.Node) -> [Text.Run] {
    switch node {
    case .text(let runs): return runs
    case .layout(_, let children), .group(let children): return children.flatMap(runs)
    default: return []
    }
}

private func pixels<V: View>(_ view: V, _ scheme: ColorScheme = .light) -> (width: Int, height: Int, at: (Int, Int) -> [UInt8]) {
    var environment = EnvironmentValues()
    environment.colorScheme = scheme
    let p = ImageRenderer(content: view).raster(environment: environment)!
    return (p.width, p.height, { x, y in
        let i = 4 * (y * p.width + x)
        return Array(p.bytes[i..<i + 4])
    })
}

// Collects the buttons a snapshot produces, as the host's hit testing does.
private func controls<V: View>(_ view: V, _ environment: EnvironmentValues = .init()) -> [ButtonControl] {
    var found: [ButtonControl] = []
    var environment = environment
    environment.onButton { found.append($0) }
    _ = render(view, environment)
    return found
}

private func click(_ control: ButtonControl, inside: Bool = true) {
    control.press()
    control.release(inside: inside)
}

@main struct Tests {
    static func main() {
        let accent = pixels(Color.accentColor.frame(width: 2, height: 2)).at(0, 0)

        // A toggle flips its binding on a click released inside, and only then.
        var wrap = false
        let isOn = Binding(get: { wrap }, set: { wrap = $0 })
        let toggle = Toggle("Wrap", isOn: isOn)
        var found = controls(toggle)
        precondition(found.count == 1)
        click(found[0])
        precondition(wrap)
        click(controls(toggle)[0], inside: false)
        precondition(wrap)
        click(controls(toggle)[0])
        precondition(!wrap)

        // The checkbox is one accessible button labelled by its title, valued 1 or 0.
        var element = render(toggle).node.accessibleElements
        precondition(element.count == 1 && element[0].label == "Wrap" && element[0].value == "0")
        precondition(element[0].traits.contains(.isButton))
        wrap = true
        precondition(render(toggle).node.accessibleElements[0].value == "1")
        // The box sits left of the label with six points between them.
        precondition(size(toggle) == [14 + 6 + 8, 14])

        // Off: an edge around a light or dark well. On: an accent box with a white check.
        wrap = false
        var p = pixels(toggle)
        var mid = p.height / 2
        precondition(p.at(0, mid) == [0, 0, 0, 64] && p.at(7, mid) == [255, 255, 255, 255])
        p = pixels(toggle, .dark)
        precondition(p.at(0, mid) == [255, 255, 255, 64] && p.at(7, mid) == [31, 31, 31, 255])
        wrap = true
        p = pixels(toggle)
        mid = p.height / 2
        precondition(p.at(1, mid) == accent && p.at(12, mid) == accent)
        precondition(p.at(6, mid - 7 + 9) == [255, 255, 255, 255])

        // A link opens its destination through the environment it appears in.
        var opened: [String] = []
        var environment = EnvironmentValues()
        environment.openURL = OpenURLAction { opened.append($0.absoluteString); return .handled }
        let site = URL(string: "https://ghostty.org")!
        let link = Link(destination: site) { Text("site") }
        found = controls(link, environment)
        precondition(found.count == 1 && opened.isEmpty)
        click(found[0], inside: false)
        precondition(opened.isEmpty)
        click(found[0])
        precondition(opened == ["https://ghostty.org"])
        // Link text takes the accent unless the label chose its own color.
        precondition(runs(render(link).node).map(\.foreground) == [Color.accentColor])
        let red = Link(destination: site) { Text("site").foregroundColor(.red) }
        precondition(runs(render(red).node).map(\.foreground) == [Color.red])

        // A determinate bar fills the offered width in proportion, clamped to the track.
        let track: [UInt8] = [0, 0, 0, 26]
        func bar(_ value: Double?, _ total: Double = 1) -> (Int) -> [UInt8] {
            let p = pixels(ProgressView(value: value, total: total).frame(width: 40))
            precondition(p.width == 40 && p.height == 6)
            return { p.at($0, 3) }
        }
        var b = bar(0.25)
        precondition(b(1) == accent && b(9) == accent && b(11) == track && b(38) == track)
        b = bar(1, 4)
        precondition(b(9) == accent && b(11) == track)
        b = bar(3, 2)
        precondition(b(1) == accent && b(38) == accent)
        for empty in [bar(nil), bar(-1), bar(1, 0), bar(.nan)] {
            precondition(empty(1) == track && empty(20) == track)
        }
        precondition(size(ProgressView(value: 0.5).frame(width: 40)) == [40, 6])

        // Indeterminate progress is a still ring: a faint track and a quarter in the accent.
        precondition(size(ProgressView()) == [16, 16])
        p = pixels(ProgressView())
        var tally: [[UInt8]: Int] = [:]
        for y in 0..<p.height { for x in 0..<p.width { tally[p.at(x, y), default: 0] += 1 } }
        precondition(p.at(8, 8) == [0, 0, 0, 0])
        let arc = tally[accent] ?? 0, faint = tally[[0, 0, 0, 38]] ?? 0
        precondition(arc > 4 && faint > 2 * arc)

        // Help is the element's accessibility help, beside its label and value. Literals take the key overload.
        element = render(Text("a").help("explain")).node.accessibleElements
        precondition(element.count == 1 && element[0].label == "a" && element[0].hint == "explain")
        let hint = String("typed")
        precondition(render(Text("b").help(hint)).node.accessibleElements[0].hint == "typed")
        wrap = false
        element = render(toggle.help("wraps lines")).node.accessibleElements
        precondition(element.count == 1 && element[0].label == "Wrap" && element[0].value == "0"
                     && element[0].hint == "wraps lines")

        print("PASS controls: toggle, link, progress bar and ring, help")
    }
}
