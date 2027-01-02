// SPDX-License-Identifier: Apache-2.0
import TirolUTInterop

private let utf8Encoding: UInt = 4

private func encode(_ text: String) -> NSString {
    text.utf8CString.withUnsafeBufferPointer {
        NSString(bytes: $0.baseAddress!, length: UInt($0.count - 1), encoding: utf8Encoding)!
    }
}

private func decode(_ text: NSString) -> String {
    withExtendedLifetime(text) {
        let count = Int(text.lengthOfBytes(usingEncoding: utf8Encoding))
        let bytes = UnsafeRawBufferPointer(start: text.utf8String()!, count: count)
        return String(decoding: bytes, as: UTF8.self)
    }
}

public struct UTType {
    private let object: TirolUTInterop.UTType

    public init?(_ identifier: String) {
        guard let type = TirolUTInterop.UTType(identifier: encode(identifier)) else { return nil }
        object = type
    }

    public init?(mimeType: String, conformingTo parent: UTType = .data) {
        guard let type = TirolUTInterop.UTType(mimeType: encode(mimeType), conformingTo: parent.object)
            else { return nil }
        object = type
    }

    public init?(filenameExtension: String, conformingTo parent: UTType = .data) {
        guard let type = TirolUTInterop.UTType(filenameExtension: encode(filenameExtension),
                                              conformingTo: parent.object) else { return nil }
        object = type
    }

    public init(exportedAs identifier: String, conformingTo parent: UTType? = nil) {
        object = TirolUTInterop.UTType.exportedType(withIdentifier: encode(identifier),
                                                   conformingTo: parent?.object)!
    }

    public var identifier: String { decode(object.identifier()) }
    public var preferredMIMEType: String? { object.preferredMIMEType().map(decode) }
    public func conforms(to other: UTType) -> Bool { object.conforms(to: other.object) }
    public func _bridgeToObjectiveC() -> TirolUTInterop.UTType { object }

    // The provider hides its global constants. Its exported-type constructor
    // creates the same declared objects without requiring a database entry.
    public static let data = Self(exportedAs: "public.data")
    public static let executable = Self(exportedAs: "public.executable")
    public static let application = Self(exportedAs: "com.apple.application")
    public static let unixExecutable = Self(exportedAs: "public.unix-executable")
    public static let folder = Self(exportedAs: "public.folder")
    public static let script = Self(exportedAs: "public.script")
    public static let plainText = Self(exportedAs: "public.plain-text")
}
