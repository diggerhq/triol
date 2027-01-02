// SPDX-License-Identifier: Apache-2.0
import Foundation

struct DataCodec<Item: Sendable>: Sendable {
    let exporting: @Sendable (Item) async throws -> Data
    let importing: @Sendable (Data) async throws -> Item

    func exportData(_ item: Item) async throws -> Data {
        try await exporting(item)
    }

    func importData(_ data: Data) async throws -> Item {
        try await importing(data)
    }
}
