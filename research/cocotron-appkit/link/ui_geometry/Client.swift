// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics
#if os(macOS)
import HostingKit
#else
import struct Foundation.CGSize
#endif

public enum Widths: PreferenceKey {
    public static var defaultValue: [Double] { [] }
    public static func reduce(value: inout [Double], nextValue: () -> [Double]) {
        value += nextValue()
    }
}

private enum Ordered: PreferenceKey {
    static var defaultValue: Int { 9 }
    static func reduce(value: inout Int, nextValue: () -> Int) {
        value = 10 * value + nextValue()
    }
}

private enum Other: PreferenceKey {
    static var defaultValue: [Double] { [-1] }
    static func reduce(value: inout [Double], nextValue: () -> [Double]) {
        value = nextValue()
    }
}

private func node<V: View>(_ value: V) -> _ViewOutputs.Node {
    V._makeView(view: .init(value), inputs: .init(environment: EnvironmentValues())).node
}

private func size(_ proxy: GeometryProxy) -> [Double] {
    let s = proxy.size
    #if os(macOS)
    return [s.width.native, s.height.native]
    #else
    return [Double(s.width), Double(s.height)]
    #endif
}

@_spi(Tirol) public func measureReader<C: View>(_ reader: GeometryReader<C>) -> _ViewOutputs.Node {
    node(reader)
}

public func exercise() {
    let host = PreferenceHost()
    var proposals: [[Double]] = [], events: [[Double]] = [], others: [[Double]] = []
    var proxies: [GeometryProxy] = []
    let reader = GeometryReader { proxy in
        proxies.append(proxy)
        let pair = size(proxy)
        proposals.append(pair)
        return Color.red.preference(key: Widths.self, value: pair)
    }
    let root = node(reader.padding(3).frame(width: 80).onPreferenceChange(Widths.self) { events.append($0) })
    precondition(proposals.isEmpty)
    func fit(_ tree: _ViewOutputs.Node, _ w: Double? = nil, _ h: Double? = nil) -> LayoutResult? {
        host.fit(tree, width: w, height: h) { _, _, _ in nil }
    }
    let result = fit(root, 200, 50)!
    precondition(result.width == 80 && result.height == 50 && result.leaves.count == 1)
    precondition(result.leaves[0].x == 3 && result.leaves[0].y == 3)
    precondition(proposals == [[74, 44]] && events == proposals)
    _ = fit(root, 90, 50)!
    precondition(events.count == 1 && proposals.count == 2)
    _ = fit(root, 90, 4)!
    precondition(events.last == [74, 0])
    precondition(fit(root, -1) == nil && fit(root, .infinity) == nil && proposals.count == 3)
    _ = fit(measureReader(reader), nil, 18)!
    precondition(proposals.last == [10, 18] && size(proxies[0]) == [74, 44])

    events.removeAll()
    func row(_ first: Double, _ second: Double) -> _ViewOutputs.Node {
        let a = Color.red.preference(key: Widths.self, value: [first])
        let b = Color.blue.preference(key: Widths.self, value: [second])
        let pair = HStack { TupleView((a, Color.red, b)) }
        let tree = VStack {
            TupleView((pair, Color.red.preference(key: Widths.self, value: [3])
                .preference(key: Other.self, value: [9])))
        }
        return node(tree.onPreferenceChange(Widths.self) { events.append($0) }
            .onPreferenceChange(Other.self) { others.append($0) })
    }
    _ = fit(row(1, 2))!
    _ = fit(row(1, 2))!
    _ = fit(row(2, 1))!
    precondition(events == [[1, 2, 3], [2, 1, 3]] && others == [[9]])
    let empty = node(Color.blue.onPreferenceChange(Widths.self) { events.append($0) }
        .onPreferenceChange(Other.self) { others.append($0) })
    _ = fit(empty)!
    _ = fit(empty)!
    precondition(events == [[1, 2, 3], [2, 1, 3], []] && others == [[9], [-1]])

    events.removeAll()
    let left = Color.red.preference(key: Widths.self, value: [4])
        .onPreferenceChange(Widths.self) { events.append($0) }
    let right = Color.blue.preference(key: Widths.self, value: [4])
        .onPreferenceChange(Widths.self) { events.append($0) }
    let siblings = node(HStack { TupleView((left, right)) })
    let failed = node(HStack { TupleView((left, Text(String("fail")))) })
    precondition(fit(failed) == nil && events.isEmpty)
    _ = fit(siblings)!
    _ = fit(siblings)!
    precondition(events == [[4], [4]])
    _ = fit(node(Color.blue))!
    _ = fit(siblings)!
    precondition(events.count == 4)
    // A non-identity default exposes any phantom seed or missing-child contribution.
    var digits: [Int] = []
    let a = Color.red.preference(key: Ordered.self, value: 1)
    let b = Color.blue.preference(key: Ordered.self, value: 2)
    let c = Color.red.preference(key: Ordered.self, value: 3)
    let ordered = HStack { TupleView((a, Color.blue, b, c)) }
    _ = fit(node(ordered.onPreferenceChange(Ordered.self) { digits.append($0) }))!
    _ = fit(node(ordered.onPreferenceChange(Ordered.self) { digits.append(-$0) }))!
    _ = fit(node(Color.red.onPreferenceChange(Ordered.self) { digits.append(-$0) }))!
    precondition(digits == [123, -9])
    precondition(!Widths._includesRemovedValues && !Widths._isReadableByHost)
    precondition(Widths._preferenceValuesEqual([1], [1]) && !Widths._preferenceValuesEqual([1], [2]))
}

#if os(Linux)
@main struct Controls {
    static func main() {
        exercise()
        print("PASS proposals, ordered preferences, identity, defaults, notifications and failed layouts")
    }
}
#endif
