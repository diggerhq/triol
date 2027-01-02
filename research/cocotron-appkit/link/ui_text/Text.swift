// SPDX-License-Identifier: Apache-2.0
#if os(macOS)
import ColorKit
public typealias Bundle = NSBundle

private func lookup(_ key: String, table: String?, bundle: Bundle?) -> String? {
    func string(_ value: String) -> NSString {
        value.utf8CString.withUnsafeBufferPointer {
            NSString(bytes: $0.baseAddress!, length: UInt($0.count - 1), encoding: UInt(NSUTF8StringEncoding))
        }
    }
    let source = bundle ?? Bundle.main
    let translation = source.localizedString(forKey: string(key), value: nil, table: table.map(string))
    guard let data = translation.data(usingEncoding: UInt(NSUTF8StringEncoding)) else { return nil }
    return withExtendedLifetime(data) {
        String(decoding: UnsafeRawBufferPointer(start: data.bytes, count: Int(data.length)), as: UTF8.self)
    }
}
#else
import class Foundation.Bundle

private func lookup(_ key: String, table: String?, bundle: Bundle?) -> String? {
    (bundle ?? .main).localizedString(forKey: key, value: nil, table: table)
}
#endif

// Frozen storage matches the client's retain and release helpers. A tag of
// zero selects the String. One selects the Swift box. The last word owns
// the modifier array independently of either payload.
@frozen public struct Text {
    public enum TruncationMode { case head, tail, middle }

    @usableFromInline final class Box {
        enum Content {
            case localized(LocalizedStringKey, String?, Bundle?)
            case joined(Text, Text)
        }
        let content: Content
        init(_ content: Content) { self.content = content }
    }

    @usableFromInline @frozen enum Storage {
        case verbatim(String)
        case boxed(Box)
    }

    @usableFromInline enum Modifier {
        case font(Font?)
        case weight(Font.Weight?)
        case bold
        case foreground(Color?)
        case tabular
    }

    @usableFromInline let storage: Storage
    @usableFromInline var modifiers: [Modifier] = []

    private init(_ storage: Storage) { self.storage = storage }

    @_disfavoredOverload
    public init<S: StringProtocol>(_ content: S) {
        self.init(.verbatim(String(content)))
    }

    public init(_ key: LocalizedStringKey, tableName: String? = nil,
                bundle: Bundle? = nil, comment: StaticString? = nil) {
        self.init(.boxed(Box(.localized(key, tableName, bundle))))
    }

    public static func + (lhs: Text, rhs: Text) -> Text { Text(.boxed(Box(.joined(lhs, rhs)))) }

    private func applying(_ modifier: Modifier) -> Self {
        var copy = self
        copy.modifiers.append(modifier)
        return copy
    }

    public func font(_ font: Font?) -> Text { applying(.font(font)) }
    public func fontWeight(_ weight: Font.Weight?) -> Text { applying(.weight(weight)) }
    public func bold() -> Text { applying(.bold) }
    public func foregroundColor(_ color: Color?) -> Text { applying(.foreground(color)) }
    public func monospacedDigit() -> Text { applying(.tabular) }

    @_spi(Tirol) public struct Run {
        public let string: String
        public let font: Font
        public let foreground: Color
        public let tabularDigits: Bool
    }

    private struct Style {
        var weight: Modifier?
        var tabular = false

        // Visit outer modifiers first, in reverse order. A nil argument
        // explicitly restores inheritance, so keep the modifier itself.
        var fontOverride: Modifier?
        var colorOverride: Modifier?

        mutating func apply(_ modifiers: [Modifier]) {
            for modifier in modifiers.reversed() {
                switch modifier {
                case .font:
                    if fontOverride == nil { fontOverride = modifier }
                case .foreground:
                    if colorOverride == nil { colorOverride = modifier }
                case .weight, .bold:
                    if weight == nil { weight = modifier }
                case .tabular: tabular = true
                }
            }
        }

        func resolve(_ string: String, in environment: EnvironmentValues) -> Run {
            var base = environment.font ?? .body
            if case .font(let font?) = fontOverride { base = font }
            var color = environment.foregroundColor ?? .primary
            if case .foreground(let value?) = colorOverride { color = value }
            switch weight {
            case .bold: base = base.bold()
            case .weight(let value?): base = base.weight(value)
            default: break
            }
            return Run(string: string, font: base, foreground: color,
                       tabularDigits: tabular)
        }
    }

    @_spi(Tirol) public func runs(in environment: EnvironmentValues) -> [Run]? {
        var pending = [(self, Style())]
        var result: [Run] = []
        while let (text, inherited) = pending.popLast() {
            var style = inherited
            style.apply(text.modifiers)
            switch text.storage {
            case .verbatim(let value):
                result.append(style.resolve(value, in: environment))
            case .boxed(let box):
                switch box.content {
                case let .localized(key, table, bundle):
                    guard let string = key.resolved(using: { lookup($0, table: table, bundle: bundle) })
                    else { return nil }
                    result.append(style.resolve(string, in: environment))
                case let .joined(left, right):
                    pending.append((right, style))
                    pending.append((left, style))
                }
            }
        }
        return result
    }
}

private enum TruncationKey: EnvironmentKey {
    static var defaultValue: Text.TruncationMode { .tail }
}

extension EnvironmentValues {
    public var truncationMode: Text.TruncationMode {
        get { self[TruncationKey.self] }
        set { self[TruncationKey.self] = newValue }
    }
}
