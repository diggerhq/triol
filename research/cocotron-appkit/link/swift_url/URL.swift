// SPDX-License-Identifier: Apache-2.0
#if TIROL_URL_HOST
import Foundation
#else
#if canImport(TirolURLInterop)
@_exported import TirolURLInterop
#endif
private func text(_ value: String) -> NSString {
    value.utf8CString.withUnsafeBytes {
        NSString(bytes: $0.baseAddress!, length: UInt($0.count - 1), encoding: 4)!
    }
}

private func string(_ value: NSString) -> String {
    withExtendedLifetime(value) {
        let bytes = UnsafeRawBufferPointer(start: TURLBytes(value),
                                           count: Int(value.lengthOfBytes(usingEncoding: 4)))
        return String(decoding: bytes, as: UTF8.self)
    }
}

extension NSString: Hashable {
    public static func == (a: NSString, b: NSString) -> Bool { TURLSame(a, b) }
    public func hash(into hasher: inout Hasher) { hasher.combine(self.hash) }
}
#endif

public struct URL: Hashable, _ObjectiveCBridgeable {
    private let ref: NSURL
    private init(_ reference: NSURL) { ref = reference }

    public init?(string: __shared String) {
        guard !string.utf8.contains(0), let parsed = TURLParse(text(string)) else { return nil }
        ref = parsed
    }

    public enum DirectoryHint {
        case isDirectory, notDirectory, checkFileSystem, inferFromPath
    }

    public init(fileURLWithPath path: __shared String) {
        self.init(filePath: path, directoryHint: .checkFileSystem)
    }

    public init(filePath path: String, directoryHint: DirectoryHint = .inferFromPath,
                relativeTo base: URL? = nil) {
        let hint: Int32
        switch directoryHint {
        case .isDirectory: hint = 1
        case .notDirectory: hint = 0
        case .checkFileSystem: hint = -1
        case .inferFromPath: hint = path.hasSuffix("/") ? 1 : 0
        }
        ref = TURLFile(text(path.isEmpty ? "." : path), hint, base?.ref)!
    }

    public var isFileURL: Bool { TURLIsFile(ref) }
    public var hasDirectoryPath: Bool { TURLDirectory(ref) }
    public var absoluteString: String { string(ref.absoluteString) }
    public var absoluteURL: URL { URL(TURLAbsolute(ref)) }
    public var path: String { ref.path.map(string) ?? "" }
    public var pathExtension: String { ref.pathExtension.map(string) ?? "" }
    public var lastPathComponent: String { ref.lastPathComponent.map(string) ?? "" }
    public var scheme: String? { ref.scheme.map(string) }
    public var host: String? { ref.host.map(string) }
    public var query: String? { ref.query.map(string) }
    public var fragment: String? { ref.fragment.map(string) }
    public func path(percentEncoded: Bool = true) -> String {
        TURLPath(ref, true, percentEncoded).map(string) ?? ""
    }

    public func appendingPathComponent(_ part: String) -> URL {
        URL(TURLAppend(ref, text(part)) ?? ref)
    }
    public func deletingLastPathComponent() -> URL { URL(TURLParent(ref) ?? ref) }
    public func deletingPathExtension() -> URL { URL(TURLStem(ref) ?? ref) }
    public var standardizedFileURL: URL { URL(TURLStandard(ref) ?? ref) }
    public func resolvingSymlinksInPath() -> URL { URL(TURLResolve(ref) ?? ref) }

    public static func == (a: URL, b: URL) -> Bool { TURLSame(a.ref, b.ref) }
    public func hash(into hasher: inout Hasher) { hasher.combine(ref.hash) }
    public func _bridgeToObjectiveC() -> NSURL { ref }
    public static func _conditionallyBridgeFromObjectiveC(_ source: NSURL, result: inout URL?) -> Bool {
        result = URL(source)
        return true
    }
    public static func _forceBridgeFromObjectiveC(_ source: NSURL, result: inout URL?) {
        result = URL(source)
    }
    public static func _unconditionallyBridgeFromObjectiveC(_ source: NSURL?) -> URL { URL(source!) }
}

public struct URLComponents {
    public let path: String
    public init?(url: __shared URL, resolvingAgainstBaseURL resolve: Bool) {
        guard let path = TURLPath(url._bridgeToObjectiveC(), resolve, false) else { return nil }
        self.path = string(path)
    }
}

public struct URLResourceValues {
    public private(set) var isDirectory: Bool?
    public private(set) var isRegularFile: Bool?
    public private(set) var isExecutable: Bool?
    // The UniformTypeIdentifiers overlay owns the typed accessor.
    @_spi(TirolURL) public private(set) var contentTypeObject: AnyObject?

    fileprivate init(_ ref: NSURL, keys: Set<NSURLResourceKey>) throws {
        for key in keys {
            let object = try readResource(ref, key)
            switch resourceName(key) {
            case "NSURLIsDirectoryKey": isDirectory = (object as? NSNumber).map(TURLBool)
            case "NSURLIsRegularFileKey": isRegularFile = (object as? NSNumber).map(TURLBool)
            case "NSURLIsExecutableKey": isExecutable = (object as? NSNumber).map(TURLBool)
            case "NSURLContentTypeKey": contentTypeObject = object
            default: break
            }
        }
    }
}

#if !TIROL_URL_HOST
private enum URLReadError: Error { case unavailable }
private func resourceName(_ key: NSURLResourceKey) -> String { string(key.rawValue) }

private func readResource(_ ref: NSURL, _ key: NSURLResourceKey) throws -> AnyObject? {
    var ok = false
    let value = withUnsafeMutablePointer(to: &ok) { TURLRead(ref, key.rawValue, $0) }
    guard ok else { throw URLReadError.unavailable }
    return value as AnyObject?
}
#endif

extension URL {
    public func resourceValues(forKeys keys: Set<NSURLResourceKey>) throws -> URLResourceValues {
        try URLResourceValues(ref, keys: keys)
    }
}
