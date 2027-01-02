// SPDX-License-Identifier: Apache-2.0
import os

let logger = Logger(subsystem: "dev.tirol", category: "startup")
let copy = logger
precondition(copy.logObject == logger.logObject)
let dso = #dsohandle
os_log(.info, dso: dso, log: copy.logObject, "startup complete")
if CommandLine.arguments.count > 1 {
    os_log(.error, dso: dso, log: logger.logObject, "unexpected %d", 42)
}
