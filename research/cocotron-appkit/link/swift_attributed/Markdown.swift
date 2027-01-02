// SPDX-License-Identifier: Apache-2.0
// Inline intents consumed by the child-exit message. No block or URL parser.
public struct InlinePresentationIntent: OptionSet, Hashable, Sendable {
    public let rawValue: UInt
    public init(rawValue: UInt) { self.rawValue = rawValue }
    public static let stronglyEmphasized = Self(rawValue: 2)
    public static let code = Self(rawValue: 4)
}

extension AttributeScopes {
    public struct FoundationAttributes {
        public enum InlinePresentationIntentAttribute: AttributedStringKey {
            public typealias Value = InlinePresentationIntent
            public static let name = "NSInlinePresentationIntent"
        }
    }
}

extension AttributedString {
    public struct MarkdownParsingOptions {
        public enum InterpretedSyntax { case full }
        public enum FailurePolicy { case throwError }
        public var allowsExtendedAttributes: Bool
        public var interpretedSyntax: InterpretedSyntax
        public var failurePolicy: FailurePolicy
        public var languageCode: String?

        public init(allowsExtendedAttributes: Bool = false, interpretedSyntax: InterpretedSyntax = .full,
                    failurePolicy: FailurePolicy = .throwError, languageCode: String? = nil) {
            self.allowsExtendedAttributes = allowsExtendedAttributes
            self.interpretedSyntax = interpretedSyntax
            self.failurePolicy = failurePolicy
            self.languageCode = languageCode
        }
    }

    private enum MarkdownError: Error { case unsupported, unmatchedDelimiter }

    public init(markdown source: String, options: MarkdownParsingOptions = .init(),
                baseURL: URL? = nil) throws {
        guard !options.allowsExtendedAttributes, options.languageCode == nil, baseURL == nil
        else { throw MarkdownError.unsupported }
        var remaining = source[...]
        var plain = ""
        var attributes: [(Range<Int>, InlinePresentationIntent)] = []
        var intent: InlinePresentationIntent = []
        var offset = 0
        while let c = remaining.popFirst() {
            if c == "`" {
                if remaining.first == "`" { throw MarkdownError.unsupported }
                intent.formSymmetricDifference(.code)
                continue
            }
            var literal = c
            if !intent.contains(.code) {
                if c == "*", remaining.first == "*" {
                    remaining.removeFirst()
                    intent.formSymmetricDifference(.stronglyEmphasized)
                    continue
                }
                if c == "\\", let next = remaining.first, "\\*`[]_".contains(next) {
                    literal = remaining.removeFirst()
                } else if "*_[]<>#~&\\>".contains(c) || c.isNewline {
                    throw MarkdownError.unsupported
                }
            }
            plain.append(literal)
            if !intent.isEmpty {
                if let last = attributes.last, last.1 == intent, last.0.upperBound == offset {
                    attributes[attributes.count - 1].0 = last.0.lowerBound..<(offset + 1)
                } else {
                    attributes.append((offset..<(offset + 1), intent))
                }
            }
            offset += 1
        }
        guard intent.isEmpty else { throw MarkdownError.unmatchedDelimiter }
        guard plain.count == offset else { throw MarkdownError.unsupported }
        self.init(plain)
        for (range, value) in attributes {
            let lower = index(startIndex, offsetByCharacters: range.lowerBound)
            let upper = index(startIndex, offsetByCharacters: range.upperBound)
            self[lower..<upper][AttributeScopes.FoundationAttributes.InlinePresentationIntentAttribute.self] = value
        }
    }
}
