// SPDX-License-Identifier: Apache-2.0
import Foundation

public struct IntentDialog {
    public let text: LocalizedStringResource
    public init(_ text: LocalizedStringResource) { self.text = text }
}

public enum InputConnectionBehavior { case `default`, connectToPreviousIntentResult }

extension String {
    public struct IntentInputOptions {
        public enum KeyboardType { case `default`, asciiCapable }
        public enum CapitalizationType { case none, sentences }
        public let keyboardType: KeyboardType
        public let capitalizationType: CapitalizationType
        public let multiline, autocorrect, smartQuotes, smartDashes: Bool

        public init(keyboardType: _const KeyboardType, capitalizationType: _const CapitalizationType,
                    multiline: _const Bool, autocorrect: _const Bool,
                    smartQuotes: _const Bool, smartDashes: _const Bool) {
            self.keyboardType = keyboardType
            self.capitalizationType = capitalizationType
            self.multiline = multiline
            self.autocorrect = autocorrect
            self.smartQuotes = smartQuotes
            self.smartDashes = smartDashes
        }
    }
}

extension Bool {
    public struct IntentDisplayName {
        public let trueLabel, falseLabel: LocalizedStringResource
        public init(trueLabel: LocalizedStringResource, falseLabel: LocalizedStringResource) {
            self.trueLabel = trueLabel
            self.falseLabel = falseLabel
        }
    }
}

extension Double: _IntentValue {
    public static var defaultResolverSpecification: EmptyResolverSpecification<Self> { .init() }
}

@propertyWrapper
public final class IntentParameter<Value: _IntentValue & Sendable> {
    public enum DoubleControlStyle { case stepper, slider }
    public enum Options {
        case text(String.IntentInputOptions?)
        case flag(Bool.IntentDisplayName?)
        case number(DoubleControlStyle, (lowerBound: Double, upperBound: Double)?)
        case choices([Value.ValueType])
        case entity
        case dynamic(any DynamicOptionsProvider)
    }

    public let title: LocalizedStringResource
    public let description: LocalizedStringResource?
    public let requestValueDialog, requestDisambiguationDialog: IntentDialog?
    public let inputConnectionBehavior: InputConnectionBehavior
    public let options: Options
    private var storage: Value?

    private init(label: LocalizedStringResource, description: LocalizedStringResource?,
                 initial: Value.UnwrappedType?, request: IntentDialog?, clarify: IntentDialog?,
                 connection: InputConnectionBehavior, options: Options) {
        title = label
        self.description = description
        requestValueDialog = request
        requestDisambiguationDialog = clarify
        inputConnectionBehavior = connection
        self.options = options
        if let initial {
            guard let value = initial as? Value else {
                preconditionFailure("Incompatible parameter default")
            }
            storage = .some(value)
        } else {
            // A missing optional parameter reads as nil. Required values need assignment.
            storage = Optional<Value.UnwrappedType>.none as? Value
        }
    }

    public var projectedValue: IntentParameter<Value> { self }
    public var wrappedValue: Value {
        get {
            guard let value = storage else { preconditionFailure("Missing required parameter") }
            return value
        }
        set { storage = .some(newValue) }
    }
}

extension IntentParameter where Value.ValueType == String {
    public convenience init(
        title: LocalizedStringResource,
        description: LocalizedStringResource? = nil,
        default initial: _const Value.UnwrappedType? = nil,
        inputOptions: String.IntentInputOptions? = nil,
        requestValueDialog: IntentDialog? = nil,
        inputConnectionBehavior: _const InputConnectionBehavior = .default
    ) {
        self.init(label: title, description: description, initial: initial,
                  request: requestValueDialog, clarify: nil,
                  connection: inputConnectionBehavior, options: .text(inputOptions))
    }
}

extension IntentParameter where Value.ValueType == Bool {
    public convenience init(
        title: LocalizedStringResource,
        description: LocalizedStringResource? = nil,
        default initial: _const Value.UnwrappedType? = nil,
        displayName: Bool.IntentDisplayName? = nil,
        requestValueDialog: IntentDialog? = nil,
        inputConnectionBehavior: _const InputConnectionBehavior = .default
    ) {
        self.init(label: title, description: description, initial: initial,
                  request: requestValueDialog, clarify: nil,
                  connection: inputConnectionBehavior, options: .flag(displayName))
    }
}

extension IntentParameter where Value.ValueType == Double {
    public convenience init(
        title: LocalizedStringResource,
        description: LocalizedStringResource? = nil,
        default initial: _const Value.UnwrappedType? = nil,
        controlStyle: _const DoubleControlStyle = .stepper,
        inclusiveRange: _const (lowerBound: Double, upperBound: Double)? = nil,
        requestValueDialog: IntentDialog? = nil,
        inputConnectionBehavior: _const InputConnectionBehavior = .default
    ) {
        self.init(label: title, description: description, initial: initial,
                  request: requestValueDialog, clarify: nil,
                  connection: inputConnectionBehavior, options: .number(controlStyle, inclusiveRange))
    }
}

extension IntentParameter where Value.ValueType: AppEnum {
    public convenience init(
        title: LocalizedStringResource,
        description: LocalizedStringResource? = nil,
        default initial: _const Value.UnwrappedType? = nil,
        requestValueDialog: IntentDialog? = nil,
        requestDisambiguationDialog: IntentDialog? = nil,
        inputConnectionBehavior: _const InputConnectionBehavior = .default,
        supportedValues: [Value.ValueType]
    ) {
        self.init(label: title, description: description, initial: initial,
                  request: requestValueDialog, clarify: requestDisambiguationDialog,
                  connection: inputConnectionBehavior, options: .choices(supportedValues))
    }
}

extension IntentParameter where Value.ValueType: AppEntity {
    public convenience init(
        title: LocalizedStringResource,
        description: LocalizedStringResource? = nil,
        default initial: _const Value.UnwrappedType? = nil,
        requestValueDialog: IntentDialog? = nil,
        requestDisambiguationDialog: IntentDialog? = nil,
        inputConnectionBehavior: _const InputConnectionBehavior = .default
    ) {
        self.init(label: title, description: description, initial: initial,
                  request: requestValueDialog, clarify: requestDisambiguationDialog,
                  connection: inputConnectionBehavior, options: .entity)
    }
}

extension IntentParameter where Value.ValueType: AppEntity {
    public convenience init<Provider: DynamicOptionsProvider>(
        title: LocalizedStringResource,
        description: LocalizedStringResource? = nil,
        requestValueDialog: IntentDialog? = nil,
        requestDisambiguationDialog: IntentDialog? = nil,
        inputConnectionBehavior: _const InputConnectionBehavior = .default,
        optionsProvider: Provider
    ) where Value.ValueType == Provider.DefaultValue.ValueType {
        self.init(label: title, description: description, initial: nil,
                  request: requestValueDialog, clarify: requestDisambiguationDialog,
                  connection: inputConnectionBehavior, options: .dynamic(optionsProvider))
    }
}

public struct ParameterSummaryString<Intent: AppIntent>: ExpressibleByStringInterpolation {
    public enum Part {
        case literal(String)
        case parameter(PartialKeyPath<Intent>)
    }
    public struct StringInterpolation: StringInterpolationProtocol {
        fileprivate var parts: [Part] = []
        public init(literalCapacity: Int, interpolationCount: Int) {
            parts.reserveCapacity(interpolationCount * 2 + 1)
        }
        public mutating func appendLiteral(_ text: String) { parts.append(.literal(text)) }
        public mutating func appendInterpolation<Value: _IntentValue & Sendable,
            Path: KeyPath<Intent, IntentParameter<Value>>>(_ path: Path) {
            parts.append(.parameter(path))
        }
    }

    public let parts: [Part]
    public init(stringLiteral value: String) { parts = [.literal(value)] }
    public init(stringInterpolation: StringInterpolation) { parts = stringInterpolation.parts }
}

public struct IntentParameterSummary<Intent: AppIntent>: ParameterSummary {
    public let string: ParameterSummaryString<Intent>
    public let table: String?
    public init(_ string: ParameterSummaryString<Intent>, table: String? = nil) {
        self.string = string
        self.table = table
    }
}
