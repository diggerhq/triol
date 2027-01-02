import Foundation

public protocol PersistentlyIdentifiable {
    static var persistentIdentifier: String { get }
}

public protocol EntityIdentifierConvertible {
    var entityIdentifierString: String { get }
    static func entityIdentifier(for string: String) -> Self?
}

public protocol ResolverSpecification {}
public struct EmptyResolverSpecification<Value>: ResolverSpecification {
    public init() {}
}

public protocol _IntentValue {
    associatedtype ValueType: _IntentValue = Self
    associatedtype UnwrappedType: _IntentValue = Self
    associatedtype Specification: ResolverSpecification
    static var defaultResolverSpecification: Specification { get }
}

public struct TypeDisplayRepresentation {
    public var name: LocalizedStringResource
    public var numericFormat: LocalizedStringResource?

    public init(name: LocalizedStringResource, numericFormat: LocalizedStringResource? = nil) {
        self.name = name
        self.numericFormat = numericFormat
    }
}

public struct DisplayRepresentation {
    public var title: LocalizedStringResource
    public var subtitle: LocalizedStringResource?
    #if TIROL_INTENT_MEDIA
    public var image: Image?
    #endif

    public init(title: LocalizedStringResource, subtitle: LocalizedStringResource? = nil) {
        self.title = title
        self.subtitle = subtitle
    }
}

public protocol TypeDisplayRepresentable {
    static var typeDisplayRepresentation: TypeDisplayRepresentation { get }
}
public protocol InstanceDisplayRepresentable: CustomLocalizedStringResourceConvertible {
    var displayRepresentation: DisplayRepresentation { get }
}
extension InstanceDisplayRepresentable {
    public var localizedStringResource: LocalizedStringResource { displayRepresentation.title }
}
public protocol DisplayRepresentable: TypeDisplayRepresentable, InstanceDisplayRepresentable {}
public protocol AppValue: _IntentValue, PersistentlyIdentifiable, TypeDisplayRepresentable {}

public protocol AppEntity: AppValue, DisplayRepresentable, Identifiable
where ID: EntityIdentifierConvertible {
    associatedtype DefaultQuery: EntityQuery where DefaultQuery.Entity == Self
    static var defaultQuery: DefaultQuery { get }
}

extension AppEntity {
    public static var defaultResolverSpecification: EmptyResolverSpecification<Self> { .init() }
}

public protocol ResultsCollection {}
extension Array: ResultsCollection where Element: _IntentValue {}
public protocol _SupportsAppDependencies {}
public protocol DynamicOptionsProvider: _SupportsAppDependencies {
    associatedtype DefaultValue: _IntentValue
    associatedtype Result: ResultsCollection
    func defaultResult() async -> DefaultValue?
    func results() async throws -> Result
}

extension DynamicOptionsProvider {
    public func defaultResult() async -> DefaultValue? { nil }
}


public protocol EntityQuery: DynamicOptionsProvider, PersistentlyIdentifiable {
    associatedtype Entity: AppEntity
    init()
    func entities(for identifiers: [Entity.ID]) async throws -> [Entity]
    func suggestedEntities() async throws -> Result
    func displayRepresentations(for identifiers: [Entity.ID]) async throws
        -> [Entity.ID: DisplayRepresentation]
}

extension EntityQuery {
    public func results() async throws -> Result { try await suggestedEntities() }

    public func displayRepresentations(for identifiers: [Entity.ID]) async throws
        -> [Entity.ID: DisplayRepresentation] {
        var output: [Entity.ID: DisplayRepresentation] = [:]
        for entity in try await entities(for: identifiers) {
            output[entity.id] = entity.displayRepresentation
        }
        return output
    }
}

public protocol EntityStringQuery: EntityQuery {
    func entities(matching string: String) async throws -> Result
}

extension String: _IntentValue {
    public static var defaultResolverSpecification: EmptyResolverSpecification<Self> { .init() }
}
extension Bool: _IntentValue {
    public static var defaultResolverSpecification: EmptyResolverSpecification<Self> { .init() }
}
extension Array: _IntentValue where Element: _IntentValue {
    public typealias ValueType = Element.ValueType
    public static var defaultResolverSpecification: EmptyResolverSpecification<Self> { .init() }
}
extension Optional: _IntentValue where Wrapped: _IntentValue {
    public typealias ValueType = Wrapped.ValueType
    public typealias UnwrappedType = Wrapped
    public static var defaultResolverSpecification: EmptyResolverSpecification<Self> { .init() }
}
