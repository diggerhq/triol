// SPDX-License-Identifier: Apache-2.0
import Foundation
@preconcurrency import UniformTypeIdentifiers

extension Never: Transferable, TransferRepresentation {
    public typealias Item = Never
    public static var transferRepresentation: Never { fatalError("Never has no representation") }
    public var body: Never { self }
}

public struct DataRepresentation<Item: Transferable>: TransferRepresentation {
    let contentType: UTType
    private let codec: DataCodec<Item>

    public init(contentType: UTType,
                exporting: @escaping @Sendable (Item) async throws -> Data,
                importing: @escaping @Sendable (Data) async throws -> Item) {
        self.contentType = contentType
        codec = DataCodec(exporting: exporting, importing: importing)
    }

    func exportData(_ item: Item) async throws -> Data {
        try await codec.exportData(item)
    }

    func importData(_ data: Data) async throws -> Item {
        try await codec.importData(data)
    }

    public var body: Never { return fatalError("DataRepresentation is a leaf") }
}
