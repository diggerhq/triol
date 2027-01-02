// SPDX-License-Identifier: Apache-2.0
import ColorKit

// Narrow NSURL-backed value for this source-built client only.
public struct URL {
    public let reference: NSURL
    public init?(string: String) {
        guard !string.utf8.contains(0), let ref = string.withCString({ TirolURL($0) }) else { return nil }
        reference = ref
    }
}
