// SPDX-License-Identifier: Apache-2.0
import _StringProcessing

@inline(never)
private func match(_ text: String) -> Bool {
    text.contains(/[^\w@%+=:,.\/-]/)
}

@_cdecl("probe")
public func probe() -> Int32 {
    guard !match(""), !match("abc_Z99@%+=:,./-"), !match("café/東京") else { return 1 }
    guard match("two words"), match("a'b"), match("a$b"), match("x\ny") else { return 2 }
    guard "abc123".contains(#/^[a-z]+\d+$/#), !"12ab".contains(#/^[a-z]+\d+$/#) else { return 3 }
    guard "αβ".contains(#/\p{Greek}+/#), !"ab".contains(#/\p{Greek}+/#) else { return 4 }
    #if WORD_BOUNDARY
    guard "a b".contains(#/\bb/#) else { return 5 }
    #endif
    return 37
}
