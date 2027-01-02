// SPDX-License-Identifier: Apache-2.0
#if os(Linux)
import class Foundation.NSLocale
#else
import TirolLocaleInterop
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
        let count = identifier.utf8.count
        return identifier.withCString { bytes in
            let name = TirolLocaleName(bytes, UInt(count))
            return NSLocale(localeIdentifier: name)
        }
        #endif
    }
}
