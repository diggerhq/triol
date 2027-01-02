// SPDX-License-Identifier: Apache-2.0
internal let osLogStringSectionName = "__TEXT,__oslogstring,cstring_literals"

public struct Logger {
    public let logObject: LogRef

    public init(subsystem: String, category: String) {
        logObject = subsystem.withCString { sub in
            category.withCString { cat in
                #if os(Linux)
                hostLog(sub, cat)
                #else
                os_log_create(sub, cat)!
                #endif
            }
        }
    }
}

extension os_log_type_t {
    public static var info: os_log_type_t { Self(rawValue: 1) }
    public static var debug: os_log_type_t { Self(rawValue: 2) }
    public static var error: os_log_type_t { Self(rawValue: 16) }
    public static var fault: os_log_type_t { Self(rawValue: 17) }
}

public func os_log(_ type: os_log_type_t, dso: UnsafeRawPointer,
                   log: LogRef, _ message: StaticString, _ args: CVarArg...) {
    precondition(args.isEmpty && message.hasPointerRepresentation)
    let format = message.utf8Start
    for i in 0..<message.utf8CodeUnitCount {
        precondition(format[i] != 37 && format[i] != 0)
    }
    emitLiteral(dso, log, type, format)
}
