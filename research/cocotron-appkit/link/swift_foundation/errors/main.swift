// SPDX-License-Identifier: Apache-2.0
import Foundation
import TirolErrors

struct Problem: TirolErrors.LocalizedError {
    var _domain: String { "org.example.test" }
    var _userInfo: AnyObject? { ["extra": 42] as NSDictionary }
    var _code: Int { -82 }
    var errorDescription: String? { "Missing 🪟\0file" }
    var failureReason: String? { "No entry" }
    var recoverySuggestion: String? { "Retry" }
    var helpAnchor: String? { "files" }
}

enum Other: TirolErrors.LocalizedError { case missing }
let empty: any TirolErrors.LocalizedError = Other.missing
precondition(empty.errorDescription == nil && empty.failureReason == nil &&
             empty.recoverySuggestion == nil && empty.helpAnchor == nil)
let source = Problem()
precondition(describe(source) == source.errorDescription)
let object = TirolErrors._convertErrorToNSError(source)
precondition(object.userInfo["extra"] as? Int == 42)
precondition(object.domain == source._domain && object.code == source._code)
precondition(object.localizedDescription == source.errorDescription)
precondition(object.localizedFailureReason == source.failureReason)
precondition(object.localizedRecoverySuggestion == source.recoverySuggestion)
precondition(object.helpAnchor == source.helpAnchor)
let original = NSError(domain: "org.example.original", code: 19,
                       userInfo: [NSLocalizedDescriptionKey: "Readable", "other": 23])
let error = TirolErrors._convertNSErrorToError(original)
precondition(describe(error) == "Readable")
precondition(error._domain == original.domain && error._code == 19)
precondition(TirolErrors._convertErrorToNSError(error) === original)
precondition((original.userInfo["other"] as? Int) == 23)
let fallback = TirolErrors._convertNSErrorToError(nil)
precondition(!TirolErrors._convertErrorToNSError(fallback).localizedDescription.isEmpty)
print("PASS localized fields, defaults, NSError identity, userInfo and nil fallback")
