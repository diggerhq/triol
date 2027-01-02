// SPDX-License-Identifier: Apache-2.0
import Foundation

public func readIcon(_ url: URL) throws -> Data {
    try Data(contentsOf: url)
}

public func exportTerminal(_ bytes: Data, _ url: URL) throws {
    try bytes.write(to: url, options: .atomic)
}
