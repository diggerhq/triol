// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import struct Foundation.AttributedString
import enum Foundation.AttributeScopes

// Styles a span through SwiftUI's keys and builds the Text, the way Ghostty's
// command palette highlights matches.
public func attributedDemand(_ title: String, highlight: Int) -> Text {
    typealias Keys = AttributeScopes.SwiftUIAttributes
    var text = AttributedString(title)
    let span = text.startIndex..<text.index(text.startIndex, offsetByCharacters: highlight)
    text[span][Keys.FontAttribute.self] = .headline
    text[span][Keys.ForegroundColorAttribute.self] = .red
    return Text(text)
}
