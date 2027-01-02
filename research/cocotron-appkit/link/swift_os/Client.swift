// SPDX-License-Identifier: Apache-2.0
import os

let logger = Logger(subsystem: "dev.tirol", category: "startup")
let copy = logger
precondition(copy.logObject == logger.logObject)
let dso = #dsohandle
os_log(.info, dso: dso, log: copy.logObject, "startup complete")
if CommandLine.arguments.last == "repeat" {
    for _ in 0..<99 {
        let next = Logger(subsystem: "dev.tirol", category: "startup")
        os_log(.info, dso: dso, log: next.logObject, "startup complete")
    }
    for i in 0..<64 {
        _ = Logger(subsystem: "dev.tirol", category: "extra-\(i)")
    }
    let exhausted = Logger(subsystem: "dev.tirol", category: "overflow")
    os_log(.info, dso: dso, log: exhausted.logObject, "disabled")
    let again = Logger(subsystem: "dev.tirol", category: "startup")
    os_log(.info, dso: dso, log: again.logObject, "startup complete")
} else if CommandLine.arguments.count > 1 {
    os_log(.error, dso: dso, log: logger.logObject, "unexpected %d", 42)
}
