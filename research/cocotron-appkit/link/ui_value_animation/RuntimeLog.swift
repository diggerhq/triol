// SPDX-License-Identifier: Apache-2.0
public import TirolRuntimeLog

public enum Log {
    // Swift initializes this once. The retained log is immutable after publication.
    nonisolated(unsafe) private static let issues: LogRef = {
        let result = "com.apple.runtime-issues".withCString { subsystem in
            "SwiftUI".withCString { os_log_create(subsystem, $0) }
        }
        guard let log = result else {
            preconditionFailure("runtime issue log allocation failed")
        }
        return log
    }()

    public static var runtimeIssuesLog: LogRef { issues }
}
