// A test-only resilient resource with nontrivial storage.
public struct LocalizedStringResource {
    public let text: String
    public init(_ text: String) { self.text = text }
}
public protocol CustomLocalizedStringResourceConvertible {
    var localizedStringResource: LocalizedStringResource { get }
}
