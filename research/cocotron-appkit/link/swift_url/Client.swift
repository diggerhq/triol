// SPDX-License-Identifier: Apache-2.0
import URLProbe

func check(_ ok: @autoclosure () -> Bool, line: UInt = #line) {
    if !ok() { fatalError("URL check \(line)") }
}

let url = URL(string: "https://example.com/a%20b/c.txt?q=1#section")!
check(url.scheme == "https" && url.host == "example.com" && !url.isFileURL)
check(url.query == "q=1" && url.fragment == "section")
check(url.path(percentEncoded: true) == "/a%20b/c.txt")
check(url.path(percentEncoded: false) == "/a b/c.txt")
check(URLComponents(url: url, resolvingAgainstBaseURL: true)?.path == "/a b/c.txt")
check(url.pathExtension == "txt" && url.lastPathComponent == "c.txt")
check(url.deletingPathExtension().lastPathComponent == "c")
check(url.deletingLastPathComponent().path == "/a b")
check(URL(string: "invalid\u{0}name") == nil && URL(string: "http://[broken") == nil)
let same = URL(string: url.absoluteString)!
check(Set([url, same, url.deletingPathExtension()]).count == 2)
let object = url._bridgeToObjectiveC()
var result: URL?
check(URL._conditionallyBridgeFromObjectiveC(object, result: &result) && result == url)
URL._forceBridgeFromObjectiveC(object, result: &result)
check(URL._unconditionallyBridgeFromObjectiveC(object)._bridgeToObjectiveC() === object)

let root = URL(filePath: CommandLine.arguments[1], directoryHint: .isDirectory)
check(root.isFileURL && root.hasDirectoryPath)
let child = URL(filePath: "a b", directoryHint: .notDirectory, relativeTo: root)
check(!child.hasDirectoryPath && child.absoluteURL.path == root.appendingPathComponent("a b").path)
check(URLComponents(url: child, resolvingAgainstBaseURL: false)?.path == "a b")
check(URLComponents(url: child, resolvingAgainstBaseURL: true)?.path == child.absoluteURL.path)
check(URL(filePath: root.path + "/").hasDirectoryPath)
check(URL(fileURLWithPath: root.path).hasDirectoryPath)
check(root.appendingPathComponent("link").resolvingSymlinksInPath().path == child.absoluteURL.path)
check(URL(filePath: root.path + "/dir/../a b").standardizedFileURL.path == child.absoluteURL.path)
let dir = try root.resourceValues(forKeys: [.isDirectoryKey, .isRegularFileKey])
check(dir.isDirectory == true && dir.isRegularFile == false && dir.isExecutable == nil)
let file = try child.absoluteURL.resourceValues(forKeys: [.isRegularFileKey, .isExecutableKey])
check(file.isRegularFile == true && file.isExecutable == false && file.isDirectory == nil)
let tool = try root.appendingPathComponent("tool").resourceValues(forKeys: [.isExecutableKey])
check(tool.isExecutable == true)
do {
    _ = try root.appendingPathComponent("missing").resourceValues(forKeys: [.isDirectoryKey])
    fatalError("missing resource accepted")
} catch {}

let unicode = root.appendingPathComponent("Grüße 🌍.txt")
check(unicode.lastPathComponent == "Grüße 🌍.txt")
check(URL(string: unicode.absoluteString)?.path == unicode.path)
let none = try root.resourceValues(forKeys: [])
check(none.isDirectory == nil && none.isRegularFile == nil && none.isExecutable == nil)
print("PASS URL, components, bridges, hashing, directory hints, symlinks and resource reads")
