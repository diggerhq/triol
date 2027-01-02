// SPDX-License-Identifier: Apache-2.0
#if os(Linux)
import class Foundation.NSLocale
#else
import TirolLocaleInterop
#if canImport(TirolURLInterop)
import TirolURLInterop
#elseif !TIROL_UNDERLYING_URL
import TirolLocaleString
#endif
#endif

public struct Locale: Sendable {
    public let identifier: String

    public init(identifier: String) {
        self.identifier = identifier
    }

    public func _bridgeToObjectiveC() -> NSLocale {
        #if os(Linux)
        return NSLocale(localeIdentifier: identifier)
        #else
        // NSUTF8StringEncoding. The terminator is not part of the identifier.
        return identifier.utf8CString.withUnsafeBytes { bytes in
            let name = NSString(bytes: bytes.baseAddress!, length: UInt(bytes.count - 1), encoding: 4)!
            return NSLocale(localeIdentifier: name)
        }
        #endif
    }
}
