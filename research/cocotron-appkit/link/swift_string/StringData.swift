// SPDX-License-Identifier: Apache-2.0
#if TIROL_STRING_HOST
import Foundation
#endif

extension String {
    public init?(data: __shared Data, encoding: Encoding) {
        guard encoding == .utf8 else { return nil }
        self.init(validating: data, as: UTF8.self)
    }
}
