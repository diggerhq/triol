// SPDX-License-Identifier: Apache-2.0
import Foundation

extension UUID: EntityIdentifierConvertible {
    public var entityIdentifierString: String { uuidString }

    public static func entityIdentifier(for string: String) -> Self? {
        UUID(uuidString: string)
    }
}
