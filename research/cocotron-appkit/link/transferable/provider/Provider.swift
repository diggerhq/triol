// SPDX-License-Identifier: Apache-2.0
import Foundation
import TirolDataInterop
import class TirolUTInterop.NSString
import TirolProviderInterop

private func string(_ value: String) -> NSString {
    value.utf8CString.withUnsafeBufferPointer {
        NSString(bytes: $0.baseAddress!, length: UInt($0.count - 1), encoding: 4)!
    }
}

// NSError is immutable. Retain the provider error, including its userInfo.
public struct TransferProviderError: Error, @unchecked Sendable {
    public let underlying: NSError
}

private enum TransferError: Error {
    case unsupportedRepresentation
    case missingData
}

extension NSItemProvider {
    public func register<T: Transferable>(_ item: @autoclosure @escaping @Sendable () -> T) {
        guard let leaf = T.transferRepresentation as? DataRepresentation<T> else { return }
        let handler = ExportHandler(item: item, encode: leaf.exportData)
        registerData(string(leaf.contentType.identifier), visibility: 0) { callback in
            handler.start { result in
                switch result {
                case .success(let data):
                    callback(data._bridgeToObjectiveC(), nil)
                case .failure(let error as TransferProviderError):
                    callback(nil, error.underlying)
                case .failure(let error):
                    callback(nil, NSError(domain: string(error._domain), code: error._code, userInfo: nil))
                }
            }
        }
    }

    public func loadTransferable<T: Transferable>(
        type: T.Type, completionHandler: @escaping @Sendable (Result<T, Error>) -> Void
    ) -> NSProgress {
        guard let leaf = type.transferRepresentation as? DataRepresentation<T> else {
            let progress = NSProgress.discrete(1)
            progress.completedUnitCount = 1
            Task.detached { completionHandler(.failure(TransferError.unsupportedRepresentation)) }
            return progress
        }
        return loadData(string(leaf.contentType.identifier)) { object, error in
            let input: Result<Data, Error>
            if let error {
                input = .failure(TransferProviderError(underlying: error))
            } else if let object {
                input = .success(Data._unconditionallyBridgeFromObjectiveC(object))
            } else {
                input = .failure(TransferError.missingData)
            }
            importResult(input, decode: leaf.importData, completion: completionHandler)
        }
    }
}
