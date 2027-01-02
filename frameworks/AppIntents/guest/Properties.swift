// SPDX-License-Identifier: Apache-2.0
import Foundation

extension DisplayRepresentation: ExpressibleByStringLiteral {
    public init(stringLiteral value: String) {
        self.init(title: LocalizedStringResource(stringLiteral: value))
    }
}

public protocol CaseDisplayRepresentable: CaseIterable, Hashable, CustomLocalizedStringResourceConvertible {
    static var caseDisplayRepresentations: [Self: DisplayRepresentation] { get }
}

extension CaseDisplayRepresentable {
    public var localizedStringResource: LocalizedStringResource {
        guard let display = Self.caseDisplayRepresentations[self] else {
            preconditionFailure("Missing case display representation")
        }
        return display.title
    }
}

public protocol StaticDisplayRepresentable: CaseDisplayRepresentable, TypeDisplayRepresentable {}

public protocol AppEnum: AppValue, RawRepresentable, StaticDisplayRepresentable
where RawValue: LosslessStringConvertible {}

extension AppEnum {
    public static var defaultResolverSpecification: some ResolverSpecification {
        EmptyResolverSpecification<Self>()
    }
}

extension Int: _IntentValue {
    public static var defaultResolverSpecification: EmptyResolverSpecification<Self> { .init() }
}

@propertyWrapper
public final class EntityProperty<Value: _IntentValue> {
    public let title: LocalizedStringResource

    // The outer Optional tracks initialization even when Value itself is nil.
    private var storage: Value?

    private init(label: LocalizedStringResource) {
        title = label
    }

    public var wrappedValue: Value {
        get {
            guard let value = storage else {
                preconditionFailure("Entity property read before assignment")
            }
            return value
        }
        set { storage = .some(newValue) }
    }
}

extension EntityProperty where Value.ValueType == String {
    public convenience init(title: LocalizedStringResource) { self.init(label: title) }
}
extension EntityProperty where Value.ValueType == Int {
    public convenience init(title: LocalizedStringResource) { self.init(label: title) }
}
extension EntityProperty where Value.ValueType: AppEnum {
    public convenience init(title: LocalizedStringResource) { self.init(label: title) }
}
