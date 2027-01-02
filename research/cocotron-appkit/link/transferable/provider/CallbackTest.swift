// SPDX-License-Identifier: Apache-2.0
import Foundation
import Synchronization

private enum Failure: Error { case encoding, provider, decoding }

@main
struct CallbackTest {
    static func main() async throws {
        let requests = Mutex(0)
        let gate = AsyncStream<Void>.makeStream()
        let handler = ExportHandler(item: {
            requests.withLock { $0 += 1; return $0 }
        }, encode: { value in
            if value == 2 { throw Failure.encoding }
            for await _ in gate.stream { break }
            return Data([UInt8(value), 0, 255])
        })
        precondition(requests.withLock { $0 } == 0)
        let pending = AsyncStream<Result<Data, Error>>.makeStream()
        let progress = handler.start { result in
            pending.continuation.yield(result)
            pending.continuation.finish()
        }
        precondition(progress.totalUnitCount == 1 && progress.completedUnitCount == 0)
        gate.continuation.yield(())
        gate.continuation.finish()
        var iterator = pending.stream.makeAsyncIterator()
        let first = try await iterator.next()!.get()
        precondition(first == Data([1, 0, 255]) && progress.completedUnitCount == 1)
        let second = await withCheckedContinuation { continuation in
            _ = handler.start { continuation.resume(returning: $0) }
        }
        guard case .failure(Failure.encoding) = second else { fatalError("export error lost") }
        precondition(requests.withLock { $0 } == 2)

        for input: Result<Data, Error> in [.success(first), .failure(Failure.provider), .success(Data())] {
            let result = await withCheckedContinuation { continuation in
                importResult(input, decode: { data in
                    await Task.yield()
                    guard let byte = data.first else { throw Failure.decoding }
                    return byte
                }, completion: { continuation.resume(returning: $0) })
            }
            switch (input, result) {
            case (.success(first), .success(1)), (.failure(Failure.provider), .failure(Failure.provider)):
                break
            case (.success(let bytes), .failure(Failure.decoding)) where bytes.isEmpty:
                break
            default: fatalError("unexpected callback result")
            }
        }
    }
}
