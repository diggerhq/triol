// SPDX-License-Identifier: Apache-2.0
public struct AccessibilityTraits: OptionSet, Sendable {
    public let rawValue: UInt64
    public init(rawValue: UInt64) { self.rawValue = rawValue }
    public static var isButton: Self { .init(rawValue: 1) }
    public static var isStaticText: Self { .init(rawValue: 2) }
    public static var updatesFrequently: Self { .init(rawValue: 4) }
}

public struct AccessibilityChildBehavior: Equatable, Sendable {
    private let mode: UInt8
    public static var ignore: Self { .init(mode: 0) }
    public static var contain: Self { .init(mode: 1) }
    public static var combine: Self { .init(mode: 2) }
}


@_spi(Tirol) public struct AccessibleElement {
    public fileprivate(set) var label: String?
    public fileprivate(set) var hint: String?
    public fileprivate(set) var value: String?
    public fileprivate(set) var traits: AccessibilityTraits = []
    public fileprivate(set) var children: [Self] = []
    fileprivate var action: ((AccessibilityAdjustmentDirection) -> Void)?

    public func adjust(_ direction: AccessibilityAdjustmentDirection) -> Bool {
        guard let action else { return false }
        action(direction)
        return true
    }
}

public struct AccessibilityAttachmentModifier: ViewModifier {
    // A list attachment spans its original siblings without combining their layout.
    fileprivate var siblings: [_ViewOutputs.Node]?
    fileprivate var label, hint, value: Text?
    fileprivate var traits: AccessibilityTraits = []
    fileprivate var hidden = false
    fileprivate var behavior: AccessibilityChildBehavior?
    fileprivate var action: ((AccessibilityAdjustmentDirection) -> Void)?

    public func body(content: Content) -> Never { preconditionFailure("primitive attachment") }
    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        _ViewOutputs(.layout(.accessibility(modifier.value, inputs.environment), [body(inputs).node]))
    }
    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        let items = body(inputs).items
        let nodes = items.map(\.node)
        return _ViewListOutputs(nodes.enumerated().map { index, node in
            var attachment = modifier.value
            if index == 0 { attachment.siblings = nodes } else { attachment.hidden = true }
            return _ViewOutputs(.layout(.accessibility(attachment, inputs.view.environment), [node]))
        })
    }
    public static func _viewListCount(inputs: _ViewListCountInputs, body: (_ViewListCountInputs) -> Int?) -> Int? {
        body(inputs)
    }

    fileprivate func apply(_ items: [AccessibleElement], in environment: EnvironmentValues) -> [AccessibleElement] {
        var element = AccessibleElement()
        if behavior == .contain {
            element.children = items
        } else if behavior == .combine {
            let labels = items.compactMap(\.label)
            if !labels.isEmpty { element.label = labels.joined(separator: ", ") }
            for item in items { element.traits.formUnion(item.traits) }
            let actions = items.compactMap(\.action)
            if actions.count == 1 { element.action = actions[0] }
        } else if behavior == nil {
            if items.count == 1 { element = items[0] }
            else if !items.isEmpty { element.children = items }
            else if label == nil && action == nil { return [] }
        }
        func string(_ text: Text?) -> String? { text?.runs(in: environment)?.map(\.string).joined() }
        element.label = string(label) ?? element.label
        element.hint = string(hint) ?? element.hint
        element.value = string(value) ?? element.value
        element.traits.formUnion(traits)
        element.action = action ?? element.action
        return [element]
    }
}

@_spi(Tirol) extension _ViewOutputs.Node {
    public var accessibleElements: [AccessibleElement] {
        switch self {
        case .text(let runs):
            return [AccessibleElement(label: runs.map(\.string).joined(), traits: .isStaticText)]
        case .group(let children): return children.flatMap(\.accessibleElements)
        case .layout(let rule, let children):
            if case .accessibility(let attachment, let environment) = rule {
                if attachment.hidden { return [] }
                let nodes = attachment.siblings ?? children
                return attachment.apply(nodes.flatMap(\.accessibleElements), in: environment)
            }
            return children.flatMap(\.accessibleElements)
        default: return []
        }
    }
}

extension View {
    public func accessibilityLabel(_ label: LocalizedStringKey) -> ModifiedContent<Self, AccessibilityAttachmentModifier> {
        modifier(.init(label: Text(label)))
    }
    public func accessibilityLabel<S: StringProtocol>(_ label: S) -> ModifiedContent<Self, AccessibilityAttachmentModifier> {
        modifier(.init(label: Text(label)))
    }
    public func accessibilityHidden(_ hidden: Bool) -> ModifiedContent<Self, AccessibilityAttachmentModifier> {
        modifier(.init(hidden: hidden))
    }
    public func accessibilityAddTraits(_ traits: AccessibilityTraits) -> ModifiedContent<Self, AccessibilityAttachmentModifier> {
        modifier(.init(traits: traits))
    }
    public func accessibilityElement(children: AccessibilityChildBehavior = .ignore) -> some View {
        modifier(AccessibilityAttachmentModifier(behavior: children))
    }
}

extension ModifiedContent where Modifier == AccessibilityAttachmentModifier {
    private func applying(_ change: (inout Modifier) -> Void) -> Self {
        var copy = modifier
        change(&copy)
        return Self(content: content, modifier: copy)
    }
    public func accessibilityHint(_ hint: LocalizedStringKey) -> Self { applying { $0.hint = Text(hint) } }
    public func accessibilityHint<S: StringProtocol>(_ hint: S) -> Self { applying { $0.hint = Text(hint) } }
    public func accessibilityLabel<S: StringProtocol>(_ label: S) -> Self { applying { $0.label = Text(label) } }
    public func accessibilityValue(_ value: LocalizedStringKey) -> Self { applying { $0.value = Text(value) } }
    public func accessibilityValue<S: StringProtocol>(_ value: S) -> Self { applying { $0.value = Text(value) } }
    public func accessibilityAddTraits(_ traits: AccessibilityTraits) -> Self { applying { $0.traits.formUnion(traits) } }
    public func accessibilityAdjustableAction(_ action: @escaping (AccessibilityAdjustmentDirection) -> Void) -> Self {
        applying { $0.action = action }
    }
}
