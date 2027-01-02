// SPDX-License-Identifier: Apache-2.0
// Value storage for short UI strings. The view and attributes use the same
// extended grapheme cluster offsets, including in nonzero-based slices.
public enum AttributeScopes {}

public protocol AttributedStringKey: SendableMetatype {
    associatedtype Value: Hashable
    static var name: String { get }
}

public struct AttributeContainer {
    private var storage: [String: Any] = [:]
    public init() {}

    public subscript<K: AttributedStringKey>(_ key: K.Type) -> K.Value? {
        get { storage[key.name] as? K.Value }
        set {
            if let value = newValue { storage[key.name] = value }
            else { storage.removeValue(forKey: key.name) }
        }
    }
}

public protocol AttributedStringProtocol: CustomStringConvertible {
    var characters: AttributedString.CharacterView { get }
    var startIndex: AttributedString.Index { get }
    var endIndex: AttributedString.Index { get }
}

extension AttributedStringProtocol {
    public var description: String { String(_characters: characters) }
    public func index(_ i: AttributedString.Index, offsetByCharacters distance: Int) -> AttributedString.Index {
        characters.index(i, offsetBy: distance)
    }
}

public struct AttributedString: AttributedStringProtocol {
    public struct Index: Comparable, Sendable {
        fileprivate let position: Int
        public static func < (lhs: Self, rhs: Self) -> Bool { lhs.position < rhs.position }
    }

    public struct CharacterView: RandomAccessCollection {
        public typealias Index = AttributedString.Index
        fileprivate let text: ArraySlice<Character>
        public var startIndex: Index { Index(position: text.startIndex) }
        public var endIndex: Index { Index(position: text.endIndex) }
        public subscript(i: Index) -> Character { text[i.position] }
        public func distance(from start: Index, to end: Index) -> Int { end.position - start.position }
        public func index(after i: Index) -> Index { index(i, offsetBy: 1) }
        public func index(before i: Index) -> Index { index(i, offsetBy: -1) }
        public func index(_ i: Index, offsetBy distance: Int) -> Index {
            let next = i.position + distance
            precondition((text.startIndex...text.endIndex).contains(i.position))
            precondition((text.startIndex...text.endIndex).contains(next))
            return Index(position: next)
        }
    }

    private var text: [Character]
    private var styles: [AttributeContainer]
    public var characters: CharacterView { CharacterView(text: text[...]) }
    public var startIndex: Index { characters.startIndex }
    public var endIndex: Index { characters.endIndex }

    public init(_ string: String, attributes: AttributeContainer = .init()) {
        text = Array(string)
        styles = Array(repeating: attributes, count: text.count)
    }

    public init(localized resource: LocalizedStringResource) {
        self.init(resource.resolve { _ in nil } ?? resource.key)
    }

    private func offsets<R: RangeExpression>(_ range: R) -> Range<Int> where R.Bound == Index {
        let bounds = range.relative(to: characters)
        return bounds.lowerBound.position..<bounds.upperBound.position
    }

    private func slice(_ span: Range<Int>) -> AttributedSubstring {
        AttributedSubstring(characters: CharacterView(text: text[span]), styles: styles[span])
    }

    private mutating func replace(_ span: Range<Int>, with part: AttributedSubstring) {
        // A text replacement can join graphemes on either side of the splice.
        // Re-segment and take the style of each new cluster's first scalar.
        text.replaceSubrange(span, with: part.characters.text)
        styles.replaceSubrange(span, with: part.styles)
        let joined = Array(String(text))
        if joined != text {
            var remapped: [AttributeContainer] = []
            var source = 0, boundary = 0, offset = 0
            for character in joined {
                while boundary + text[source].utf8.count <= offset {
                    boundary += text[source].utf8.count
                    source += 1
                }
                remapped.append(styles[source])
                offset += character.utf8.count
            }
            text = joined
            styles = remapped
        }
    }

    public subscript<R: RangeExpression>(_ range: R) -> AttributedSubstring where R.Bound == Index {
        get { slice(offsets(range)) }
        set { replace(offsets(range), with: newValue) }
        _modify {
            let span = offsets(range)
            var part = slice(span)
            defer {
                if text[span].elementsEqual(part.characters.text, by: { $0.utf8.elementsEqual($1.utf8) }) {
                    styles.replaceSubrange(span, with: part.styles)
                } else {
                    replace(span, with: part)
                }
            }
            yield &part
        }
    }
}

public struct AttributedSubstring: AttributedStringProtocol {
    public let characters: AttributedString.CharacterView
    fileprivate var styles: ArraySlice<AttributeContainer>
    public var startIndex: AttributedString.Index { characters.startIndex }
    public var endIndex: AttributedString.Index { characters.endIndex }

    public subscript<K: AttributedStringKey>(_ key: K.Type) -> K.Value? {
        get {
            guard let value = styles.first?[key] else { return nil }
            return styles.dropFirst().allSatisfy { $0[key] == value } ? value : nil
        }
        set {
            for i in styles.indices { styles[i][key] = newValue }
        }
    }
}

extension String {
    public init(_characters view: AttributedString.CharacterView) {
        self.init(view.text)
    }
    public init(_ slice: Slice<AttributedString.CharacterView>) {
        self.init(slice.base.text[slice.startIndex.position..<slice.endIndex.position])
    }
}
