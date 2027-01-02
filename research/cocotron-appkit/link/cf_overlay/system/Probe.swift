// SPDX-License-Identifier: Apache-2.0
import System

@inline(never)
private func matches(_ input: String, _ expected: String) -> Bool {
    let path = FilePath(input)
    return path.string.utf8.elementsEqual(expected.utf8)
}

@_cdecl("probe")
public func probe() -> Int32 {
    guard matches("", ""), matches("////", "/") else { return 1 }
    guard matches("//tmp//a///b/", "/tmp/a/b"), matches("a///b/", "a/b") else { return 2 }
    guard matches("./../a/./b/..", "./../a/./b/.."), matches("a\\b", "a\\b") else { return 3 }
    guard matches("a//café/東京/", "a/café/東京"), matches("e\u{301}", "e\u{301}") else { return 4 }
    guard matches("/a\0/b", "/a") else { return 5 }
    return 37
}
