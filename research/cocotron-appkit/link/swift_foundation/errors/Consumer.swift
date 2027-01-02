// SPDX-License-Identifier: Apache-2.0
import Foundation
import TirolErrorInterop

public enum ScriptFailure: LocalizedError {
    case invalid
    public var errorDescription: String? { "Invalid value" }
}

public func describe(_ object: NSError?) -> String {
    _convertNSErrorToError(object).localizedDescription
}

public func exportError(_ error: any Error) -> NSError {
    _convertErrorToNSError(error)
}
