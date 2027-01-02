// SPDX-License-Identifier: Apache-2.0
import Foundation
#if os(Linux)
typealias TransferProgress = Progress
#else
import TirolProviderInterop
typealias TransferProgress = NSProgress
#endif

// Constructing a registration stores the autoclosure. Only a load evaluates it.
struct ExportHandler<Item: Sendable>: Sendable {
    let item: @Sendable () -> Item
    let encode: @Sendable (Item) async throws -> Data

    func start(_ completion: @escaping @Sendable (Result<Data, Error>) -> Void) -> TransferProgress {
        #if os(Linux)
        let progress = Progress.discreteProgress(totalUnitCount: 1)
        #else
        let progress = NSProgress.discrete(1)
        #endif
        Task.detached {
            let result: Result<Data, Error>
            do { result = .success(try await encode(item())) }
            catch { result = .failure(error) }
            progress.completedUnitCount = 1
            completion(result)
        }
        return progress
    }
}

func importResult<Item: Sendable>(
    _ input: Result<Data, Error>,
    decode: @escaping @Sendable (Data) async throws -> Item,
    completion: @escaping @Sendable (Result<Item, Error>) -> Void
) {
    Task.detached {
        do { completion(.success(try await decode(input.get()))) }
        catch { completion(.failure(error)) }
    }
}
