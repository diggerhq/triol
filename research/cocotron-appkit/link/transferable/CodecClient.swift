// SPDX-License-Identifier: Apache-2.0
import Foundation
#if !os(Linux)
import UniformTypeIdentifiers
@testable import CoreTransferable
#endif

enum Failure: Error { case encoding, decoding }

struct Message: Sendable {
    let bytes: [UInt8]

    static func export(_ value: Message) async throws -> Data {
        await Task.yield()
        guard value.bytes != [0xfe] else { throw Failure.encoding }
        return Data(value.bytes)
    }

    static func decode(_ data: Data) async throws -> Message {
        await Task.yield()
        guard data != Data([0xff]) else { throw Failure.decoding }
        return Message(bytes: Array(data))
    }
}

#if !os(Linux)
extension Message: Transferable {
    static var transferRepresentation: DataRepresentation<Message> {
        DataRepresentation(contentType: .data, exporting: export, importing: decode)
    }
}

#if WRONG_ITEM
struct Unrelated: Transferable {
    static var transferRepresentation: DataRepresentation<Message> {
        Message.transferRepresentation
    }
}
#endif

#if NOT_TRANSFERABLE
struct Plain: Sendable {}
typealias Invalid = DataRepresentation<Plain>
#endif
#endif

@main
struct CodecClient {
    static func main() async throws {
        #if !os(Linux)
        let representation = Message.transferRepresentation
        precondition(representation.contentType.identifier == "public.data")
        let codec = representation
        #else
        let codec = DataCodec<Message>(exporting: Message.export, importing: Message.decode)
        #endif
        for bytes: [UInt8] in [[], [0, 1, 0, 255], Array(0...255)] {
            let data = try await codec.exportData(Message(bytes: bytes))
            precondition(data == Data(bytes))
            let result = try await codec.importData(data)
            precondition(result.bytes == bytes)
        }
        do {
            _ = try await codec.exportData(Message(bytes: [0xfe]))
            preconditionFailure("export succeeded")
        } catch Failure.encoding {}
        do {
            _ = try await codec.importData(Data([0xff]))
            preconditionFailure("import succeeded")
        } catch Failure.decoding {}
    }
}
