// Test input only. Model the two URL properties without importing Linux
// Foundation's competing DataProtocol and ContiguousBytes conformances.
public struct URL {
    public var absoluteURL: URL { self }
    public var host: String? { nil }
    public let path: String
    public let isFileURL: Bool
    public init(fileURLWithPath path: String) { self.path = path; isFileURL = true }
    public init?(string: String) { self.path = string; isFileURL = false }
}
