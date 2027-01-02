// Test-only Foundation inputs. Never used in the ARM64 build.
public struct Data {
    public let bytes: [UInt8]
    public init(_ bytes: [UInt8]) { self.bytes = bytes }
}
public struct URL {
    public let path: String
    public init(fileURLWithPath path: String) { self.path = path }
}
