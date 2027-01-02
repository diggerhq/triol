// SPDX-License-Identifier: Apache-2.0
import Foundation

extension PersistentlyIdentifiable {
    public static var persistentIdentifier: String { String(reflecting: Self.self) }
}

public struct IntentDescription {
    public let text: LocalizedStringResource
    public init(_ text: LocalizedStringResource) { self.text = text }
}

public enum IntentAuthenticationPolicy {
    case alwaysAllowed
    case requiresAuthentication
    case requiresLocalDeviceAuthentication
}

public protocol ParameterSummary {}

private struct TitleSummary: ParameterSummary {
    let title: LocalizedStringResource
}

public protocol AppIntent: PersistentlyIdentifiable, _SupportsAppDependencies, Sendable {
    associatedtype PerformResult: IntentResult
    associatedtype SummaryContent: ParameterSummary
    static var title: LocalizedStringResource { get }
    static var description: IntentDescription? { get }
    static var openAppWhenRun: Bool { get }
    static var authenticationPolicy: IntentAuthenticationPolicy { get }
    static var parameterSummary: SummaryContent { get }
    init()
    func perform() async throws -> PerformResult
}

extension AppIntent {
    public static var persistentIdentifier: String { String(reflecting: Self.self) }
    public static var description: IntentDescription? { nil }
    public static var openAppWhenRun: Bool { false }
    public static var authenticationPolicy: IntentAuthenticationPolicy { .alwaysAllowed }
    public static var parameterSummary: some ParameterSummary { TitleSummary(title: title) }
}

public protocol IntentResult {}
public protocol ReturnsValue<Value>: IntentResult {
    associatedtype Value
    var value: Value? { get }
}

public struct IntentResultContainer<Value, OpensApp, ShowsSnippet, ProvidesDialog>: IntentResult {
    public let value: Value?
    fileprivate init(value: Value?) { self.value = value }
}

extension IntentResultContainer: ReturnsValue {}

extension IntentResult {
    public static func result() -> Self
    where Self == IntentResultContainer<Never, Never, Never, Never> {
        Self(value: nil)
    }

    public static func result<Value: _IntentValue>(value: Value) -> Self
    where Self == IntentResultContainer<Value, Never, Never, Never> {
        Self(value: .some(value))
    }
}
