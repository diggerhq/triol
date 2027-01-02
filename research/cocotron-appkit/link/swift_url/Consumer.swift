// SPDX-License-Identifier: Apache-2.0
import Foundation

public func checkURL(_ value: String, keys: Set<NSURLResourceKey>) throws -> Bool {
    guard let url = URL(string: value),
          let parts = URLComponents(url: url, resolvingAgainstBaseURL: true) else { return false }
    let roundTrip = URL._unconditionallyBridgeFromObjectiveC(url._bridgeToObjectiveC())
    guard url == roundTrip, parts.path == url.path(percentEncoded: false) else { return false }
    return try url.resourceValues(forKeys: keys).isRegularFile == true
}
