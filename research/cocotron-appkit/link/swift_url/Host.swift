// SPDX-License-Identifier: Apache-2.0
// Linux behavior checks only. Match the Clang helpers using swift-corelibs Foundation.
import Foundation

public typealias NSURLResourceKey = Foundation.URLResourceKey
func text(_ value: String) -> String { value }
func string(_ value: String) -> String { value }
func TURLParse(_ value: String) -> NSURL? { NSURLComponents(string: value) == nil ? nil : NSURL(string: value) }
func TURLFile(_ path: String, _ hint: Int32, _ base: NSURL?) -> NSURL? {
    let relative = base as Foundation.URL?
    return hint < 0 ? NSURL(fileURLWithPath: path, relativeTo: relative)
                    : NSURL(fileURLWithPath: path, isDirectory: hint != 0, relativeTo: relative)
}
func TURLAbsolute(_ ref: NSURL) -> NSURL { ref.absoluteURL! as NSURL }
func TURLIsFile(_ ref: NSURL) -> Bool { ref.isFileURL }
func TURLDirectory(_ ref: NSURL) -> Bool { ref.hasDirectoryPath }
func TURLAppend(_ ref: NSURL, _ part: String) -> NSURL? { ref.appendingPathComponent(part) as NSURL? }
func TURLParent(_ ref: NSURL) -> NSURL? { ref.deletingLastPathComponent as NSURL? }
func TURLStem(_ ref: NSURL) -> NSURL? { ref.deletingPathExtension as NSURL? }
func TURLStandard(_ ref: NSURL) -> NSURL? { ref.standardizingPath as NSURL? }
func TURLResolve(_ ref: NSURL) -> NSURL? { (ref as Foundation.URL).resolvingSymlinksInPath() as NSURL }
func TURLPath(_ ref: NSURL, _ resolve: Bool, _ encoded: Bool) -> String? {
    let parts = NSURLComponents(string: resolve ? ref.absoluteString : ref.relativeString)
    return encoded ? parts?.percentEncodedPath : parts?.path
}
func TURLSame(_ a: NSObject, _ b: NSObject) -> Bool { a.isEqual(b) }
func TURLBool(_ value: NSNumber) -> Bool { value.boolValue }
func resourceName(_ key: NSURLResourceKey) -> String { key.rawValue }
func readResource(_ ref: NSURL, _ key: NSURLResourceKey) throws -> AnyObject? {
    try ref.resourceValues(forKeys: [key])[key] as AnyObject?
}
