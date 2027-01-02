// SPDX-License-Identifier: Apache-2.0
import os

@_cdecl("probe")
public func probe() -> Int32 {
    let logger = Logger(subsystem: "dev.tirol", category: "startup")
    let copy = logger
    let again = Logger(subsystem: "dev.tirol", category: "startup")
    let other = Logger(subsystem: "dev.tirol", category: "other")
    guard copy.logObject === logger.logObject, again.logObject === copy.logObject,
          other.logObject !== logger.logObject else { return 1 }
    os_log(.debug, dso: #dsohandle, log: copy.logObject, "filtered")
    os_log(.info, dso: #dsohandle, log: again.logObject, "startup complete")
    os_log(.error, dso: #dsohandle, log: other.logObject, "failed")
    os_log(.fault, dso: #dsohandle, log: logger.logObject, "fault")
    return 37
}
