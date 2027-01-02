// SPDX-License-Identifier: Apache-2.0
private enum SelectionSessionKey: EnvironmentKey {
    static var defaultValue: TextSelectionSession? { nil }
}

// A host supplies character offsets after hit testing. Each mounted text leaf
// has its own range, even when two leaves display identical strings.
@_spi(Tirol) public final class TextSelectionSession {
    public private(set) var strings: [String] = []
    private var selection: (leaf: Int, anchor: Int, caret: Int)?
    private var previous: [String]?

    public init() {}

    public func mount<V: View>(_ content: V, in environment: EnvironmentValues = .init()) -> _ViewOutputs {
        clear()
        return redraw(content, in: environment)
    }

    public func redraw<V: View>(_ content: V, in environment: EnvironmentValues = .init()) -> _ViewOutputs {
        previous = strings
        strings = []
        defer { previous = nil }
        var env = environment
        env[SelectionSessionKey.self] = self
        let output = V._makeView(view: .init(content), inputs: .init(environment: env))
        if let s = selection, !strings.indices.contains(s.leaf) { clear() }
        return output
    }

    public func clear() { selection = nil }

    @discardableResult
    public func begin(leaf: Int, at offset: Int) -> Bool {
        clear()
        guard strings.indices.contains(leaf), (0...strings[leaf].count).contains(offset) else { return false }
        selection = (leaf, offset, offset)
        return true
    }

    public func extend(to offset: Int) {
        guard let s = selection else { return }
        selection?.caret = min(strings[s.leaf].count, max(0, offset))
    }

    public var selectedText: String? {
        guard let s = selection, s.anchor != s.caret else { return nil }
        return String(strings[s.leaf].prefix(max(s.anchor, s.caret)).dropFirst(min(s.anchor, s.caret)))
    }

    static func resolve(_ runs: [Text.Run], in environment: EnvironmentValues) -> [Text.Run] {
        guard environment[SelectableKey.self], let session = environment[SelectionSessionKey.self] else {
            return runs
        }
        guard let previous = session.previous else { return runs }
        let text = runs.map(\.string).joined()
        let index = session.strings.count
        session.strings.append(text)
        guard let s = session.selection, s.leaf == index else { return runs }
        guard previous[index].utf8.elementsEqual(text.utf8) else {
            session.clear()
            return runs
        }
        guard s.anchor != s.caret else { return runs }

        // Resolve graphemes across joined styles before splitting individual
        // runs. A combining mark can be in a different run from its base.
        let start = text.prefix(min(s.anchor, s.caret)).utf8.count
        let end = text.prefix(max(s.anchor, s.caret)).utf8.count
        var offset = 0
        var result: [Text.Run] = []
        for run in runs {
            let bytes = run.string.utf8
            let lo = min(bytes.count, max(0, start - offset))
            let hi = min(bytes.count, max(0, end - offset))
            offset += bytes.count
            guard lo < hi else { result.append(run); continue }
            func append(_ range: Range<Int>, _ color: Color) {
                guard !range.isEmpty else { return }
                let part = bytes.dropFirst(range.lowerBound).prefix(range.count)
                result.append(.init(string: String(decoding: part, as: UTF8.self), font: run.font,
                                    foreground: color, tabularDigits: run.tabularDigits))
            }
            append(0..<lo, run.foreground)
            append(lo..<hi, run.foreground == .blue ? .orange : .blue)
            append(hi..<bytes.count, run.foreground)
        }
        return result
    }
}
