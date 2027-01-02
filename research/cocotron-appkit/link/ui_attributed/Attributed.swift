// SPDX-License-Identifier: Apache-2.0
// SwiftUI's attribute keys for Foundation.AttributedString. The scope and key
// protocol come from the shared Foundation (Darwin) or the real Foundation
// (Linux); SwiftUI only adds the nested types and their conformances.
#if os(macOS)
import enum Foundation.AttributeScopes
import protocol Foundation.AttributedStringKey
#else
import Foundation
#endif

extension AttributeScopes {
    // Ghostty binds both keys' metadata directly, so they are frozen.
    public struct SwiftUIAttributes {
        @frozen public enum FontAttribute: AttributedStringKey {
            public typealias Value = Font
            public static let name = "SwiftUI.Font"
        }

        @frozen public enum ForegroundColorAttribute: AttributedStringKey {
            public typealias Value = Color
            public static let name = "SwiftUI.ForegroundColor"
        }
    }
}

// Attribute values must be Hashable. Both types are immutable values behind a
// private reference, so they are also safe to share between tasks. Hashes use
// only what equality preserves: equal fonts resolve alike, and equal colors
// resolve to the same components.
extension Font: Hashable, @unchecked Sendable {
    public func hash(into hasher: inout Hasher) {
        let resolved = resolved(scale: 1)
        hasher.combine(resolved.points)
        hasher.combine(resolved.design)
    }
}

extension Color: Hashable, @unchecked Sendable {
    public func hash(into hasher: inout Hasher) {
        guard let c = resolved(in: .light) else { return hasher.combine(0 as UInt8) }
        hasher.combine(c.red)
        hasher.combine(c.green)
        hasher.combine(c.blue)
        hasher.combine(c.opacity)
    }
}
