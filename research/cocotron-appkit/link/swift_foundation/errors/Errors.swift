// SPDX-License-Identifier: Apache-2.0
#if os(Linux)
import Foundation
#else
import TirolErrorInterop
#if canImport(TirolURLInterop)
import TirolURLInterop
#elseif !TIROL_UNDERLYING_URL
import TirolLocaleString
#endif

private func errorText(_ value: NSString) -> String {
    withExtendedLifetime(value) {
        let bytes = UnsafeRawBufferPointer(start: TirolErrorBytes(value), count: Int(TirolErrorLength(value)))
        return String(decoding: bytes, as: UTF8.self)
    }
}

private func errorString(_ value: String) -> NSString {
    value.utf8CString.withUnsafeBytes {
        NSString(bytes: $0.baseAddress!, length: UInt($0.count - 1), encoding: 4)!
    }
}
#endif

public protocol LocalizedError: Error {
    var errorDescription: String? { get }
    var failureReason: String? { get }
    var recoverySuggestion: String? { get }
    var helpAnchor: String? { get }
}

extension LocalizedError {
    public var errorDescription: String? { nil }
    public var failureReason: String? { nil }
    public var recoverySuggestion: String? { nil }
    public var helpAnchor: String? { nil }
}

// Keep the original object, including its userInfo and subclass behavior.
// Avoid relying on the private representation of a Swift Error existential.
private struct ImportedError: Error, @unchecked Sendable {
    let original: NSError
    #if os(Linux)
    var _domain: String { original.domain }
    #else
    var _domain: String { errorText(original.domain) }
    func _getEmbeddedNSError() -> AnyObject? { original }
    #endif
    var _code: Int { original.code }
    var _userInfo: AnyObject? { original.userInfo as AnyObject? }
}

private enum MissingError: Error { case nilError }

public func _convertNSErrorToError(_ error: NSError?) -> any Error {
    guard let error else { return MissingError.nilError }
    return ImportedError(original: error)
}

public func _convertErrorToNSError(_ error: any Error) -> NSError {
    if let imported = error as? ImportedError { return imported.original }
    let localized = error as? any LocalizedError
    #if os(Linux)
    var info = error._userInfo as? [String: Any] ?? [:]
    if let value = localized?.errorDescription { info[NSLocalizedDescriptionKey] = value }
    if let value = localized?.failureReason { info[NSLocalizedFailureReasonErrorKey] = value }
    if let value = localized?.recoverySuggestion { info[NSLocalizedRecoverySuggestionErrorKey] = value }
    if let value = localized?.helpAnchor { info[NSHelpAnchorErrorKey] = value }
    return NSError(domain: error._domain, code: error._code, userInfo: info)
    #else
    return TirolMakeError(errorString(error._domain), error._code, error._userInfo as? NSDictionary,
                          localized?.errorDescription.map(errorString),
                          localized?.failureReason.map(errorString),
                          localized?.recoverySuggestion.map(errorString),
                          localized?.helpAnchor.map(errorString))
    #endif
}

extension Error {
    public var localizedDescription: String {
        let original = _convertErrorToNSError(self)
        #if os(Linux)
        return original.localizedDescription
        #else
        return errorText(original.localizedDescription)
        #endif
    }
}
