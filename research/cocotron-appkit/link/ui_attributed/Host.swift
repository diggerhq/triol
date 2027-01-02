// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import Foundation

private typealias Keys = AttributeScopes.SwiftUIAttributes

private func span(_ text: AttributedString, _ from: Int, _ to: Int) -> Range<AttributedString.Index> {
    text.index(text.startIndex, offsetByCharacters: from)..<text.index(text.startIndex, offsetByCharacters: to)
}

private func runs(_ text: Text, _ environment: EnvironmentValues = .init()) -> [Text.Run] {
    text.runs(in: environment)!
}

private func same(_ run: Text.Run, _ string: String, _ font: Font, _ color: Color) -> Bool {
    run.string == string && run.font == font && run.foreground == color
}

private func pixels(_ view: some View) -> (width: Int, height: Int, at: (Int, Int) -> [UInt8]) {
    let p = ImageRenderer(content: view).raster(environment: .init())!
    return (p.width, p.height, { x, y in
        let i = 4 * (y * p.width + x)
        return Array(p.bytes[i..<i + 4])
    })
}

// Columns holding a pixel whose color channels lean clearly toward one channel.
private func columns(_ image: (width: Int, height: Int, at: (Int, Int) -> [UInt8]), _ channel: Int) -> [Int] {
    (0..<image.width).filter { x in
        (0..<image.height).contains { y in
            let p = image.at(x, y)
            return p[3] > 128 && (0..<3).allSatisfy { $0 == channel || Int(p[channel]) > Int(p[$0]) + 100 }
        }
    }
}

@main struct Tests {
    static func main() {
        precondition(Keys.FontAttribute.name == "SwiftUI.Font")
        precondition(Keys.ForegroundColorAttribute.name == "SwiftUI.ForegroundColor")

        // Overlapping font and color spans split into the longest agreeing runs.
        var text = AttributedString("Hello world")
        text[span(text, 0, 5)][Keys.FontAttribute.self] = .title
        text[span(text, 3, 8)][Keys.ForegroundColorAttribute.self] = .red
        let split = runs(Text(text))
        precondition(split.count == 4)
        precondition(same(split[0], "Hel", .title, .primary))
        precondition(same(split[1], "lo", .title, .red))
        precondition(same(split[2], " wo", .body, .red))
        precondition(same(split[3], "rld", .body, .primary))

        // Attributes win over the Text's and the environment's font and color;
        // unattributed characters take them. Weight modifiers apply to every run.
        let styled = runs(Text(text).font(.caption).foregroundColor(.blue).bold())
        precondition(same(styled[0], "Hel", Font.title.bold(), .blue))
        precondition(same(styled[1], "lo", Font.title.bold(), .red))
        precondition(same(styled[3], "rld", Font.caption.bold(), .blue))
        var environment = EnvironmentValues()
        environment.font = .headline
        environment.foregroundColor = .secondary
        let inherited = runs(Text(text), environment)
        precondition(same(inherited[0], "Hel", .title, .secondary))
        precondition(same(inherited[2], " wo", .headline, .red))

        // Without attributes it renders like the plain string, in one run.
        let plain = runs(Text(AttributedString("plain")).foregroundColor(.blue))
        precondition(plain.count == 1 && same(plain[0], "plain", .body, .blue))
        let empty = runs(Text(AttributedString("")))
        precondition(empty.count == 1 && empty[0].string == "")

        // Attributes are per character: a styled emoji sequence stays one run,
        // and a composed character keeps its own color.
        var emoji = AttributedString("a👩‍👩‍👧é!")
        emoji[span(emoji, 1, 2)][Keys.ForegroundColorAttribute.self] = .red
        emoji[span(emoji, 2, 3)][Keys.ForegroundColorAttribute.self] = .blue
        let marks = runs(Text(emoji))
        precondition(marks.map(\.string) == ["a", "👩‍👩‍👧", "é", "!"])
        precondition(marks.map(\.foreground) == [.primary, .red, .blue, .primary])

        // Joining keeps the attributed runs and adds the plain text after them.
        let joined = runs(Text(text) + Text("!"))
        precondition(joined.map(\.string) == ["Hel", "lo", " wo", "rld", "!"])

        // Equal values hash alike, so attribute values can be compared and stored.
        precondition(Set([Font.title, .title, .body]).count == 2)
        precondition(Set([Color.red, .red, .blue]).count == 2)

        // Painted: the red run sits left of the blue run.
        var pair = AttributedString("MM")
        pair[span(pair, 0, 1)][Keys.ForegroundColorAttribute.self] = .red
        pair[span(pair, 1, 2)][Keys.ForegroundColorAttribute.self] = .blue
        let image = pixels(Text(pair))
        let red = columns(image, 0), blue = columns(image, 2)
        precondition(!red.isEmpty && !blue.isEmpty)
        precondition(red.max()! < blue.min()!)
        print("PASS attributed text")
    }
}
