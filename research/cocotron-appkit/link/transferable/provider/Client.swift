// SPDX-License-Identifier: Apache-2.0
import CoreTransferable
import Foundation
import TirolProviderInterop
import UniformTypeIdentifiers

struct Payload: Transferable {
    let bytes: [UInt8]
    static var transferRepresentation: DataRepresentation<Self> {
        DataRepresentation(contentType: .data,
                           exporting: { Data($0.bytes) },
                           importing: { Payload(bytes: Array($0)) })
    }
}

@main
struct Client {
    static func main() async throws {
        guard let provider = NSItemProvider() else { fatalError("NSItemProvider init failed") }
        provider.register(Payload(bytes: [1, 0, 255]))
        let loaded = try await withCheckedThrowingContinuation { continuation in
            _ = provider.loadTransferable(type: Payload.self) { result in
                continuation.resume(with: result)
            }
        }
        precondition(loaded.bytes == [1, 0, 255])
    }
}
